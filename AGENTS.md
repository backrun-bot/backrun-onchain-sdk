# Guide for AI coding agents

You are adding **backrun-onchain** to someone's Solana arbitrage bot. This page
is enough for the usual job. The README has the byte layouts, which you do not
need: the SDK lays every account and byte.

## What it is

One instruction carries a menu of 2 to 4 pools of one coin. The on-chain
program prices every route on live state, picks the best, sizes it, trades it,
and reverts unless the payer's base account gained at least
`min_profit` after a 10% fee on the profit. So:

- The bot finds candidates. The program decides route, direction and size.
- The bot's quote is used for ONE thing here: the compute limit.
- The SDK does no RPC, no signing, no sending.

Start from `examples/build_trade.rs`: it is complete and compiles. The crate
re-exports `Pubkey`, `Instruction` and `AccountMeta`; other solana versions in the
bot need a conversion (README, "Adding the crate").

## Steps

1. **Read the pools** (the bot does it) and fill one struct per pool, table below.
2. **Menu:** `RouterBuilder::new(payer, Base::WSol)` or `Base::Usdc`, then
   `.token(TokenMint::new(mint, token_program))`. The token program is the owner
   of the mint account; a wrong one gives wrong token accounts.
   Then `.pool(..)` for each pool; position 0 is the first one added.
3. **Bridge (3 pools, 3 hops) only:** `.token` is the coin, `.bridge` the known mint
   between, usually USDC. One pool each of base/token, token/bridge, base/bridge.
4. **PumpSwap in the menu:** `.pump_globals(..)`, see below.
5. **Limits:** `.amount_ceiling(lamports)` and `.min_profit(lamports)`. The trade never
   exceeds the balance (plus the vault), so a high ceiling is fine. `min_profit` is
   after the 10% fee and before the priority fee: include that yourself.
6. **Money:** `.capital(CapitalMode::self_funded())` or `CapitalMode::vault()` (the
   program lends what is missing, same 10% fee).
7. **Compute:** `estimate_compute` (2 hops) or `estimate_cycle` (bridge), after
   everything above is set. Then
   `.compute(ComputeBudget::new(units).with_price(micro_lamports))`.
8. `.no_fail(false)` (the default) so that "no arbitrage" fails (55) instead of landing, then `.build()?`.
9. **Send** `fire.instructions`, in order, as a v0 transaction with a lookup table.

## The compute reserve: a cheap insurance

The program cannot see the transaction's real limit; it plans with the number it is given. Now
and then a swap costs a little more than expected, and with nothing left over the whole
transaction fails. The transaction therefore asks for 15,000 more than the program is told. It is
protection, not a way to earn more: for better results raise the program's budget.

- `ComputeBudget::new(units)`: what the program is told. The SDK adds 15,000 to the
  transaction's limit by itself. Do not add it to `units` too.
- The transaction's limit is the sum, and the priority fee is charged on the sum.
- The reserve goes ON TOP. Do not cut `units` to make room for it: a smaller search costs more
  than the reserve saves. A bot that asked for 250,000 until now uses `new(250_000)`, and the
  transaction asks for 265,000.
- 15,000 is the recommended default, not a rule. 10,000 is also good (it saved about 89% of such
  trades in our test, 15,000 about 95%, 5,000 about 72%). Always keep it above 5,000.
- `.with_reserve(units)` REPLACES the 15,000. Needed when the transaction does more: the reserve + what
  the bot's other instructions use, + `KAMINO_FLASH_CU` with Kamino. For MULTI: `compute_reserve`.
- The published benchmarks (https://www.backrun.bot/benchmarks.html) are with NO reserve. Compare
  them with the program's budget: 200,000 + 15,000 is their 200k row, not 215k.
- Under 5,000 `build()` refuses (`SdkError::ReserveTooSmall`). Use 15,000 unless the user asks for
  another number.

## The quote for the estimate

| | `RouteQuote` (2 hops) | `CycleQuote` (bridge) |
|---|---|---|
| pools | `buy`, `sell`: menu positions | `pools`: three menu positions in trade order |
| bins, ticks | TOTAL of both legs: `bins` for DLMM, `ticks` for Orca, Raydium CLMM and DLMM Pro | `steps`: ONE number per pool, in the order of `pools` |

- DLMM bins include the active one: a trade inside it is 1, never 0.
- Ticks are INITIALIZED ticks crossed; a trade inside the current range is 0.
- One quote is enough when you know only the best route. Give all profitable ones if you have them.
- The estimate has a minimum, so different cheap trades give the same number. That is not a bug.
- `estimate_cycle` covers bridge menus of exactly 3 pools. With 4, choose the limit from the README table.

## Pool fields that are not simply copied

| pool | field | value |
|---|---|---|
| DLMM | `bitmap_extension` | the address if that account exists, else `None` |
| DLMM | `bin_arrays` | 1 to 8 that EXIST: the one with the active bin and 2 on each side |
| PumpSwap | `coin_creator` | `None` when it is the zero address |
| PumpSwap | `third_party` | `pda::pump_is_third_party(&creator, &base_mint)`; `creator` and `coin_creator` are different fields |
| PumpSwap | `trade_v2` | true when the quote is wSOL or USDC and it is not a cashback coin |
| PumpSwap | mayhem coins | `is_mayhem_mode` true: skip the pool |
| DAMM v2 | `compounding` | pool account byte 484 equals 2 |
| Orca | `oracle` | `pda::orca_oracle(&whirlpool)`, always, even if it does not exist |
| Orca, Raydium CLMM | `tick_arrays` | up to 5 that EXIST, centred on the current tick |
| Raydium CLMM | `tickarray_bitmap_extension` | the address if that account exists, else `None` |
| DLMM Pro | `oracle` | `pda::dlmm_pro_oracle(&pool)` |
| DLMM Pro | `bitmap_extension` | `Some(pda::dlmm_pro_bitmap_extension(&pool))` when pool byte 576 is not 0 |
| DLMM Pro | `tick_arrays` | up to 8 that EXIST, nearest first; `pda::dlmm_pro_tick_array(&pool, index)`, current index from `pda::dlmm_pro_tick_array_index(tick, spacing)` |

`PumpGlobals` comes from Pump's GlobalConfig account: any one of its 8
`protocol_fee_recipients` and any one of its 8 `buyback_fee_recipients`, but
**only one whose own token account of the quote mint exists**:
`pda::associated_token_address(&recipient, &quote_mint, &constants::SPL_TOKEN)`.
Otherwise the swap fails with 6027. Check it when you read GlobalConfig. A
`trade_v2` pool pays the buyback recipient only, so that is the one that matters
most. Tessera pools are refused.

## Must be true before the first trade

- The payer has token accounts for the base, the token and the bridge mint. The
  program creates none, also with the vault.
- There is a lookup table. Nearly no trade fits in 1,232 bytes without one, and
  `build()` does not check the size. README, "Transaction size", says what to put in it.

## Do not

- **Do not set `cu_tail`, `dd_coeffs`, `cl_extra` or `cu_rows`.** They are legacy and
  deprecated. Do not offer them as a setting or tune them: the program's own
  figures come from far more trades than anyone can test by hand. If a trade needs more
  room, raise the number in `ComputeBudget::new`.
- Do not set `refine_iters` or `walk_cap` either.
- Do not reorder accounts, edit the instruction data, or put instructions in front of a
  Kamino borrow.
- Do not lower the estimate to save fees. Too little compute makes the trade smaller or loses it.
- Do not simulate before each send as a safety check: the program reverts by itself when the
  profit is not there.
- Never invent an address. Every one comes from an account you read, a `pda::` function or `constants`.

## Errors

`build()` returns a typed `SdkError` that names the pool and the cause. Do not retry it; fix the input.

On chain, do not write your own table. `read_failure(&logs)` returns whose error it
was, and `.action()` what to do: `Forget`, `DropPool`, `BanPool`, `FixSetup`,
`SmallerCeiling`, `MoreCompute`, `UseOwnFunds`, `FixBuild`, `NotOurs` or `Alert`.
`program_code(n)` explains a number of the program itself. Never pass it a number
without knowing that it is the program's.

What it does, if you need to check by hand. First find WHOSE error it is: the first log line
`Program <address> failed: custom program error: 0x..`. If the address is not
`constants::PROGRAM_ID`, the number belongs to that DEX or to the Token program,
and the same number can mean something else here.

| ours | meaning | the bot should |
|---|---|---|
| 55, 50, 57 | no arbitrage left, or not enough profit | forget it; this is most failures |
| 84 | the pool's reserves are out of range | drop the pool for now |
| 0, 144 | a token account of the payer is missing | create it |
| 105 | the vault holds less than a FIXED size asked for; not expected otherwise | use a smaller ceiling |
| 56, 113 | the payer's base token account is not a normal one | fix the setup |
| 101 | vault lending is off | use own funds |
| 59, 115, 116, 124, 125, 134 | the pool or token misbehaved; reverted | never use that pool again |
| 3, 40..49, 82, 83, 91..97, 99, 120, 122, 123, 126..128, 130..133, 135..137, 139..143 | wrong build, or an SDK older than the program | stop retrying, fix it |
| any other | should not happen | stop and alert a person |

A DEX's own error: drop the quote, and stop using the pool if it repeats.

No number, and `Computational budget exceeded` or `exceeded CUs meter` in the log: out of compute. Raise
`with_reserve` first, then the limit.

## Check your work

- `cargo test`, and build one trade of each shape the bot will send.
- Then simulate one real trade by RPC (`simulateTransaction`, signature check off) with
  current pools. Error 55 means the build is RIGHT and there was no arbitrage.
- Ask the owner before sending anything with real money.
- A program upgrade does not need an SDK update. Only a new transaction format does: the program then answers error 130.
- Host fees (DLMM, DLMM Pro, DAMM v2) are paid to the payer's base token account by themselves, when the program claims them.
  Nothing to set. They are not claimed on every trade: do not add them to the bot's quotes.
