# backrun-onchain-sdk

Instruction builder for **backrun-onchain**, the on-chain arbitrage program at
`BackRN8iAAGeHRz8U6vUnXSbENa9YoMgtsNaNjrsNeAX`.

It works with the program that is live on mainnet. **A program upgrade does not
make you update the SDK.** You must update only if the transaction format
changes (today: router core version 4, account layout v2); we will announce
that, and the program refuses an old format with error 130 before any money
moves.

New in 0.4.1 (documentation; transactions are built exactly as in 0.4.0):

* The SDK is no longer tied to one program build. `TARGET_PROGRAM_VERSION` is
  deprecated.
* Host fees are yours: see [Host fees](#host-fees).
* The reserve figures are from a new test of the live program.

New in 0.4.0:

* `estimate_compute` for 2-hop menus and `estimate_cycle` for 3-hop cycles:
  the compute a menu needs, from your own quotes (see Compute budget).
* An automatic compute reserve of 15,000: the transaction's limit is always
  above the budget the program is told. `ComputeBudget::with_reserve` and
  `MultiBuilder::compute_reserve` change it; under 5,000 is refused.
* `DammV2Pool` has a new field, `compounding`: set it when you build the
  struct. `ComputeBudget` has a new field, `reserve`.
* `read_failure` and `program_code`: what went wrong with a transaction and
  what to do about it.
* `pda::orca_oracle` and `pda::pump_is_third_party`.
* `cu_tail` and the other compute knobs are deprecated: see Legacy compute
  knobs.

**Good to know:** the transaction asks for 15,000 more compute than the program
is told. See [The reserve: a cheap insurance](#the-reserve-a-cheap-insurance).

**Using an AI coding agent?** Give it [AGENTS.md](AGENTS.md). It has the
whole task in order, the rules that are easy to miss and what each error
means. A complete example that compiles is `examples/build_trade.rs`.

The crate is pure: no RPC, no signing. You read the pool state yourself, name
the pools' accounts with the per-venue structs below, and get back the
`solana_instruction::Instruction`(s) of one transaction. Everything the
program checks before it touches a pool is checked in `build()` first, so a
malformed instruction fails on your machine, not on chain.

## Adding the crate

```toml
[dependencies]
backrun-onchain-sdk = { git = "https://github.com/backrun-bot/backrun-onchain-sdk" }
```

It is built on the split solana crates, `solana-pubkey` and
`solana-instruction`, both exactly 3.0.0, and re-exports `Pubkey`,
`Instruction` and `AccountMeta`. If your bot uses another version of the
solana crates, the types differ ("expected Pubkey, found Pubkey"): convert at
the edge with `Pubkey::new_from_array(key.to_bytes())`. `use
backrun_onchain_sdk::*` also brings in the crate's own `Result`; import by
name where you need the standard one.

## What the program does

One instruction carries a MENU: 2 to 4 pools of one token (optionally a third
mint, the bridge, for 3-hop cycles), a size ceiling and a profit floor. The
program

1. parses the instruction data and derives where every account must sit,
   refusing the list if the count, the writability, a venue program or a
   header account differs from the layout (a clean reject before anything
   runs);
2. reads every pool from its own on-chain state and ranks every route the
   menu admits (buy on pool i, sell on pool j; the 3-hop cycles when a bridge
   mint is named);
3. sizes the best route against live pool state within the compute budget
   you gave it, then executes the swaps by CPI into the venue programs;
4. measures the payer's BASE token account before and after. The trade must
   gain at least `fee + min_profit` in base units or the whole instruction
   reverts (error 50). When no route clears the floor at sizing time nothing
   is traded: the instruction reverts with error 55, or ends as a clean no-op
   when `no_fail` is set.

The base is wSOL (base byte 0) or USDC (base byte 1). Every route starts and
ends in the base.

There are two instructions:

* **Router** (opcode `0xA2`): one menu.
  `RouterBuilder`.
* **Multi** (8-byte discriminator): 2 to 4 menus of different tokens in one
  instruction, each decided on its own. `MultiBuilder`.

## Venues

| id | venue | program | routed |
|---|---|---|---|
| 0 | Meteora DLMM | `LBUZKhRxPF3XUpBCjp4YzTKgLccjZhTSDM9YuVaPwxo` | yes |
| 2 | Meteora DAMM v2 (cp-amm) | `cpamdpZCGKUy5JxQXB4dcpGPiikHawvSWAd6mEn1sGG` | yes |
| 3 | Orca Whirlpool | `whirLbMiicVdio4qvUfM5KAg6Ct8VwpYzGff3uctyCc` | yes |
| 4 | Raydium AMM V4 | `675kPX9MHTjS2zt1qfr1NYHuzeLXfQM9H24wFSUt1Mp8` | yes |
| 6 | Raydium CP-Swap (CPMM) | `CPMMoo8L3F4NbTegBCKVNunggL7H1ZpdTHKxQB5qKP1C` | yes |
| 7 | Raydium CLMM | `CAMMCzo5YL8w4VFF8KVHrK22GGUsp5VTaW7grrKgrWqK` | yes |
| 8 | Meteora DLMM Pro | `dPro1D5wiqnGMH8vMDG23jh35btTHoWdyqXjqkqxe8n` | yes |

`router::supported_venues()` returns the eight routed venues. Tessera V is
still part of the account layout (the SDK keeps `TesseraPool` and its tables),
but the live program was compiled without it: `build()` refuses a menu with
a Tessera pool (`SdkError::VenueOff`), as the program would with 133.

Which route the program can SIZE for a given mix is its own decision; a route
it cannot size is skipped, never fired blind. The SDK builds any mix of the
routed venues.

## The router instruction data

```
[0xA2][core 26 B][pool table 4 B x n_pools][extension block, only if flags b2]
```

At most 96 bytes in total. Strict receive: reserved bits zero, fixed payload
lengths, nothing after the last byte the format defines.

### Core (26 bytes, little-endian)

| offset in data | size | field | rule |
|---|---|---|---|
| 1 | u8 | version | 4 |
| 2 | u8 | flags | b0 no_fail, b1 flash loan (the vault lends), b2 extension block follows, b4 fixed size; b3, b5, b6, b7 must be 0 |
| 3 | u8 | shape | bits 0-3 pool count (2..=4), bits 4-5 extra mints (0, or 1 with a bridge), bits 6-7 max legs - 1 (0 = 2 legs, 1 = 3 legs; must be 1 exactly when extra mints is 1) |
| 4 | u8 | base | 0 wSOL, 1 USDC |
| 5 | u32 | cu_budget | the compute the program may spend, without the reserve; 1..=1,400,000 (see Compute budget) |
| 9 | u64 | min_profit | profit floor in base units, NET of the protocol fee |
| 17 | u64 | amount_ceiling | the largest input in base units; never 0. Under fixed size: the exact input |
| 25 | u16 | cu_tail | legacy, leave it 0 (see Legacy compute knobs); else 100..=14,000, in units of 100 CU |

Fixed size (b4) skips the sizing: the one route the pins leave is fired at
`amount_ceiling`. It requires exactly one allowed route.

### Pool table (4 bytes per pool, in pool order)

| byte | field |
|---|---|
| 0 | venue id (table above) |
| 1 | flags (below) |
| 2 | n_dyn: bin / tick arrays laid in the group, 0..=8 (DLMM, Orca, Raydium CLMM, DLMM Pro only) |
| 3 | mints: lo nibble = lower mint index, hi nibble = higher (0 base, 1 token, 2 bridge) |

The mints byte names the pool's role: `0x10` D (base/token), `0x20` X
(base/bridge), `0x21` I (token/bridge). A 2-leg menu is all D pools. A 3-leg
menu needs at least one pool of each role; its 2-hop routes run over D pools
only, its 3-hop cycles go D -> I -> X or X -> I -> D.

Pool flag bits:

| bit | venue | meaning |
|---|---|---|
| b0 | DLMM | the bin array bitmap extension is laid in the group |
| b0 | Raydium CLMM | the tick array bitmap extension is laid |
| b0 | DLMM Pro | the tick array bitmap extension is laid |
| b0 | Pump | coin creator set: the creator vault ATA, its authority and pool_v2 are laid |
| b1 | Pump | cashback coin (fee model; lays nothing) |
| b2 | Pump | third-party (non-canonical) pool (fee model; lays nothing) |
| b3 | Pump | trade through PumpSwap V2 (compact form; not with b1) |
| b4 | Pump | OWN_QUOTE: the pool is quoted in the bridge mint, its group carries its own quote-side fee accounts. Required on exactly such a pool, refused on any other |
| b6 | every venue | SIDE: the pool's first side (DLMM x, DAMM / Orca a, CPMM / CLMM token_0, DLMM Pro x) is the pair's HIGHER mint index. Pump and Raydium V4 never carry it |
| b7 | every venue | CONSTANT: price this leg at its current spot price, no walk. X pools only. Ignored on a DLMM Pro pool (that leg is always walked) |

Any other bit is refused (130). The SDK sets every bit from the structs you
fill; you never set one by hand.

### Extension block (flags b2)

A sequence of `[tag u8][len u8][payload]`, tags strictly ascending, each at
most once. Set them through `RouterExt`; leave a field `None` for the
program's compiled default.

| tag | len | RouterExt field | meaning |
|---|---|---|---|
| 0x01 | 8 | `route_pin` | allow bits over 2-hop routes: bit i*8 + j = buy on pool i, sell on pool j |
| 0x03 | 8 | `builder_slot` | the slot you built at; printed in the log only |
| 0x04 | 1 | `refine_iters` | leave it unset; 1..=32 |
| 0x05 | 1 | `log_level` | `LogLevel::Default` 0, `Verbose` 1, `Minimal` 2, `Off` 3 |
| 0x06 | 2 | `walk_cap` | leave it unset |
| 0x09 | 8 | `route3_pin` | 3-leg menus only: allow bits over 3-hop cycles, bit a*16 + b*4 + c |
| 0x07, 0x08, 0x40.. | | `dd_coeffs`, `cl_extra`, `cu_rows` | legacy, never set them (see Legacy compute knobs) |
| 0xC1 | 1..=7 | `memo` | a label printed in the program's STATUS log line: printable ASCII 0x21..=0x7E, no spaces |
| 0xC0, 0xC2..=0xFF | any | `ancillary` | skipped by the program; all ancillary tags, the memo included, 16 bytes at most |

In a 3-leg menu a present pin names its class's complete set and the other
class is empty unless its own pin is present too. A pin bit outside the
routes the menu admits is refused (130).

Leave `refine_iters` and `walk_cap` unset too: the program's own values are
the right choice.

## The account list (layout v2)

The list is a function of the instruction data alone. Four parts, in this
order, no filler of any kind; the program id never appears in it.

**1. Fixed header, 11 slots.**

| slot | account | writable |
|---|---|---|
| 0 | payer | writable signer |
| 1 | base mint (wSOL or USDC) | no |
| 2 | payer's base ATA (classic Token program): the profit guard | yes |
| 3 | one of the compiled fee accounts of the base (see Fees) | yes |
| 4 | vault state PDA of the base | no |
| 5 | vault token account of the base | yes when the vault lends (flags b1), no otherwise |
| 6 | Token program | no |
| 7 | Token-2022 program | no |
| 8 | System program | no |
| 9 | Associated Token program | no |
| 10 | Memo program | no |

**2. Mint blocks, 2 slots per non-base mint:** the mint (readonly), the
payer's ATA of it (writable; it must exist, belong to the payer, and carry no
delegate or close authority). Mint 1 is the token; mint 2 the bridge (3-leg
menus only).

**3. Venue blocks, one per distinct venue in the menu, in venue-id order:**
the venue program, then its fixed accounts, listed once however many pools
use it. All readonly unless marked.

| venue | block |
|---|---|
| DLMM | program, event authority `D1ZN9Wj1fRSUQfCjhvnu1hqDMT7hzjzBBpi12nVniYD6` |
| Pump | program, global config `ADyA8hdefvWN2dbGGWFotbzWxrAvLW83WG6QCVXvJKqw`, event authority `GS4CU59F31iL7aR2Q8zVS8DRrcRnXX1yjQ66TqNVQnaR`, fee config `5PHirr8joyTMp9JMm6nW7hNDVyEYdkzDqazxPD7RaTjx`, the payer's user volume accumulator (w), the buyback fee recipient's ATA of the BASE mint (w); plus, when any Pump pool of the instruction trades the V1 form (b3 clear or b1 set): protocol fee recipient, its base-mint ATA (w), buyback fee recipient, the user volume accumulator's base-mint ATA (w), fee program `pfeeUxB6jkeY1Hxd7CsFCAjcbHA9rWtchMGdZ6VojVZ`, global volume accumulator `C2aFPdENg4A2HQsmrd5rTw5TaYBX5Ku887cWjbFKtZpw` |
| DAMM v2 | program, pool authority `HLnpSz9h2S4hiLQ43rnSD9XkcUThA7B8hQMKmDaiTLcC`, event authority `3rmHSu74h1ZcmAisVcWerTCiRDQbUrBKmcwptYGjHfet`, Instructions sysvar |
| Orca | program |
| Raydium V4 | program, authority `5Q544fKrFoe6tsEbD7S8EmxGTJYAKtTVhAW5Q5pge4j1` |
| CPMM | program, authority `GpMZbSM2GgvTKHJirzeGfMFoaZ8UR2X7F4v8vHTvxFbL` |
| Raydium CLMM | program |
| DLMM Pro | program, pool authority `FSUXyUKbTJ4A5Ccz5M6Uo4J2myc3RsDKTPU9vZwyeXru`, event authority `6D8NF9HL6eTrheURXz9fLvrL1L7Uzfy5JAA2bCAUEN13` |

**4. Pool groups, one per pool, in pool-table order:** the venue program
again as a MARKER (readonly), the pool's own accounts, the optional accounts
its flag bits add, then its bin / tick arrays (writable).

| venue | required | optional (flag bit) | arrays |
|---|---|---|---|
| DLMM | lb_pair, reserve_x, reserve_y, oracle (all w) | b0: bin array bitmap extension (w) | bin arrays, 1..=8 |
| Pump | pool, pool base vault, pool quote vault (w) | b0: coin creator vault ATA (w), creator vault authority, pool_v2; b4: buyback recipient quote ATA (w), + protocol fee recipient quote ATA (w) on the V1 form, + user volume accumulator quote ATA (w) on a cashback coin, all of the pool's quote mint | none |
| DAMM v2 | pool, vault_a, vault_b (w) | none | none |
| Orca | whirlpool, vault_a, vault_b, oracle (w) | none | tick arrays, 1..=8 |
| Raydium V4 | amm, coin_vault, pc_vault (w) | none | none |
| CPMM | pool (w), amm_config, vault_0, vault_1, observation (w) | none | none |
| Raydium CLMM | pool_state (w), amm_config, vault_0, vault_1, observation (w) | b0: tick array bitmap extension (w) | tick arrays, 1..=8 |
| DLMM Pro | pool, reserve_x, reserve_y, oracle (all w) | b0: tick array bitmap extension (w) | tick arrays, 1..=8 |

The only repeats allowed are the group markers (each repeats its venue
block's program) and a readonly account two pools share (a Raydium
amm_config of one fee tier). Where a venue's swap wants an optional account
you did not lay (a DLMM bitmap extension, a DAMM referral account), the
program passes the venue program account it already holds.

A transaction may lock at most 64 distinct accounts; `build()` counts them
(repeats are free).

### Venue notes

* **DLMM**: lay the bin arrays around the active bin covering both swap
  directions: the one holding the active bin and 2 on each side, 5 in all, is a
  good default.
* **Pump**: `PumpGlobals` holds two addresses read from Pump's GlobalConfig
  account: one of its 8 `protocol_fee_recipients` and one of its 8
  `buyback_fee_recipients`; one pair per instruction. The recipient's own
  token account of the quote mint must exist, or the Pump swap fails with
  6027: `pda::associated_token_address(&recipient, &quote_mint, &SPL_TOKEN)`.
  Check it once when you read GlobalConfig. A `trade_v2` pool pays the buyback
  recipient only; the protocol recipient matters for V1 pools, but the field
  is always required.
  `third_party` is
  `pda::pump_is_third_party(creator, base_mint)`. Skip pools with
  `is_mayhem_mode` set: they pay other recipients, which this SDK does not
  name. A pool's quote mint must be its role
  base: wSOL / USDC on a D or X pool, the bridge mint on an I pool. The SDK
  derives the user volume accumulator, the creator vault accounts and every
  quote ATA. Set `trade_v2` when the quote is wSOL or USDC on the classic
  Token program and the coin is not cashback (V2 is cheaper and lays fewer
  accounts).
* **Orca**: lay the oracle always (writable): `pda::orca_oracle(whirlpool)`. 5 tick arrays centred on the
  current one cover both directions.
* **Raydium CLMM**: lay the bitmap extension when it exists; up to 5 tick
  arrays centred on the current one.
* **DLMM Pro**: pool account offsets: token_x_mint 8, token_y_mint 40,
  reserve_x 72, reserve_y 104, current tick (i32) 560, tick_spacing (u16) 564,
  bitmap extension flag 576. The oracle is `pda::dlmm_pro_oracle(pool)`; the
  bitmap extension `pda::dlmm_pro_bitmap_extension(pool)`, laid exactly when
  byte 576 is nonzero; tick arrays `pda::dlmm_pro_tick_array(pool, index)`
  with `pda::dlmm_pro_tick_array_index(tick, tick_spacing)` for the current
  one. Lay up to 8 arrays that exist, nearest the current one first; their
  order on the wire does not matter.
* **Raydium V4** and **CPMM** need no arrays.

Fields of the pools the example does not show, all from the pool account
except where noted:

| struct | fields |
|---|---|
| `DammV2Pool` | `pool`, `token_a_mint`, `token_b_mint`, `token_a_vault`, `token_b_vault`, `compounding` (byte 484 equals 2) |
| `RaydiumV4Pool` | `amm`, `coin_mint`, `pc_mint`, `coin_vault`, `pc_vault` |
| `RaydiumCpmmPool` | `pool`, `amm_config`, `token_0_mint`, `token_1_mint`, `token_0_vault`, `token_1_vault`, `observation` |
| `RaydiumClmmPool` | `pool_state`, `amm_config`, `token_mint_0`, `token_mint_1`, `token_vault_0`, `token_vault_1`, `observation`, `tickarray_bitmap_extension` (`Some` when the account exists), `tick_arrays` (that exist) |

## Capital modes

| mode | flags b1 | header | fee |
|---|---|---|---|
| `CapitalMode::self_funded()` | clear | slot 3 = a compiled fee account, slot 5 readonly | paid by the program from the payer's base ATA into slot 3 |
| `CapitalMode::vault()` | set | slot 5 writable | folded into the vault's repayment |
| `CapitalMode::kamino(ctx, amount)` | clear | as self-funded | as self-funded; the Kamino flash fee is added to `min_profit` by the SDK |

Self-funded: the payer trades the base they hold; each route is sized at or
below `amount_ceiling` and the payer's balance, so a ceiling above the
balance is fine. An empty base account finds nothing (55).

Vault: the program's vault of the base lends the SHORTFALL between the sized
trade and the payer's balance inside the instruction, and takes principal
plus fee back before it ends. The route is sized to what the payer and the
vault hold together: a small vault means a smaller trade. A paused vault
refuses (101).

Kamino: a `flash_borrow_reserve_liquidity` / `flash_repay_reserve_liquidity`
pair from Kamino's Main Market reserve wraps the program instruction at the
transaction level (Kamino forbids both by CPI). The borrow pre-credits the
payer's base ATA, so the program sees a self-funded payer. `build()` returns
the borrow, the program instruction and the repay in order; the repay
carries the borrow's instruction index, so do not insert instructions in
front of them afterwards (`kamino::verify_flash_indices` catches it). Build
the `KaminoFlashCtx` from the reserve account's bytes
(`constants::KLEND_SOL_RESERVE` / `KLEND_USDC_RESERVE`).

`self_funded_paying(fee_account)` / `vault_paying(fee_account)` name one of
the five compiled fee accounts of the base instead of the first, which
spreads write locks when many of your transactions land in one slot.

## Fees

Compiled into the deployed program:

* **10% of realized profit** (1,000 bps), in base units, rounded down. The
  guard is `gain >= fee + min_profit`, so your floor is NET of the fee. No
  profit, no fee: a skipped or reverted instruction pays nothing to the
  program.
* Header slot 3 must be one of these (error 99 otherwise):
  wSOL `feeAHJoX9cX7nET2XfFTRTQ3k7eLqerfNP7f9RrvGCK`,
  `feeBMu7b5RnLuXTdhLjjKdDNWWCd9UxSGT6j7iHGL6v`,
  `feeCfWFZJsqVWp2euqEU2hntLyCr1TcD3eWfwtUix3Y`,
  `feeDcRJbiBhxVVrMacnC1ryMQpaCQEQfGL5ao6ptvbG`,
  `feeEwX8pKZHdy9QRVVQhq8b9BNvRWCTDaEoZwGUHXKV`;
  USDC `feeFoXoPS6u8s1DDSw93vTJ197ZMdS7JYmHRSBNqbfs`,
  `feeGVi18ZbhVbc1hVgNmAqdSxBTA8x3XAKpRNBrRev5`,
  `feeHZxwYypeEKMvSEowczvy8fkiGK8d4zA58UHWeJtQ`,
  `feeRXesHrdCrtZn5woTmZfe63NzEPvpigz7cHPb9s8i`,
  `feeXYZkd1BuwVMj5aNdRu6N9HEfx2aupitHgaNuNEra`.
* A Kamino wrap also pays Kamino's flash fee (`fee_sf / 2^60` of the
  borrowed amount, rounded up, at least 1 unit); the SDK adds it to the
  floor.

The venues' own swap fees are inside the swaps and are what the sizer
prices.

### Host fees

Meteora DLMM, DLMM Pro and DAMM v2 share a part of their own protocol fee with
whoever brings the swap (host fee or referral fee). **It goes to you:** the
program has the venue pay it into your base token account (wSOL or USDC)
during the swap. It does not make the swap more expensive, and there is
nothing to set and no account to add.

It is part of the trade's gain, so it helps to reach `min_profit`, and the 10%
fee applies to it like to the rest. In our test it added about 1% to the
trader's profit.

**It is not claimed on every trade:**

* The payment costs a little compute. On DLMM and DLMM Pro the program skips
  it when the budget leaves no room for it: the trade itself comes first.
* It is claimed only where the venue pays it in the base token. Some pools
  take their fee in the other token.

So treat it as an extra and do not count on it in your quotes.

## Compute budget

### The reserve: a cheap insurance

The program cannot see the transaction's real limit (Solana has no active
call for that on mainnet). It believes the number you give it, and it searches
and sizes the trade to fit. Sometimes a swap then costs a little more than
expected. With nothing left over, the whole transaction runs out of compute: a
good trade is lost, and you still pay the fee.

The reserve is for those trades: the transaction asks for a little more than
the program is told. **The SDK adds 15,000 for you.** That is our
recommendation, not a rule: 10,000 is also good. Whatever you choose, **always
keep it above 5,000**.

How often it matters, in our test of 124,991 real opportunities:

| program's budget | trades that run out of compute, no reserve | with the 15,000 reserve |
|---|---|---|
| 180,000 | 1.45% | 0.07% |
| 200,000 | 0.48% | 0.01% |
| 220,000 | 0.10% | 0.002% |
| 250,000 | 0.03% | 0.002% |
| 340,000 and more | almost none | almost none |

How many of them each reserve saved, for budgets from 180,000 to 300,000:

| reserve | trades saved | |
|---|---|---|
| 15,000 | about 95% | recommended, the default |
| 10,000 | about 89% | also good |
| 5,000 | about 72% | the minimum; better to stay above it |

It costs only the priority fee on the reserved units, so add it whenever the
transaction has compute to spare.

**It is not a way to earn more.** For better results raise the program's
budget: a larger budget also loses a few trades this way, but it finds more
and trades larger. At the same transaction limit, a larger budget earned more
in our test than a reserve did.

So there are two numbers, and the SDK writes each where it belongs:

| number | where it goes | example |
|---|---|---|
| the program's budget, `ComputeBudget::new(units)` | the instruction data; the program plans with it | 250,000 |
| the reserve, added by itself | only the transaction's limit; the program is not told | 15,000 |
| the transaction's limit, the two together | `SetComputeUnitLimit` | **265,000** |

```rust
ComputeBudget::new(250_000)                      // the transaction asks for 265,000
ComputeBudget::new(250_000).with_reserve(25_000) // your own reserve: 275,000
```

**Add it on top.** Choose the program's budget first: your estimate, or the
number you have tested. Do not cut that budget to make room for the reserve; a
smaller search loses much more than the reserve saves. The priority fee is
charged on the total, also for compute you do not use.

**Changing it.** These numbers are for a transaction with nothing else in it.
`.with_reserve(units)` sets another number (it replaces the 15,000):

* Higher when the transaction does more: your reserve plus what your own
  instructions use, plus `KAMINO_FLASH_CU` under `CapitalMode::kamino`. The SDK
  does not add these for you.
* Lower to save a little priority fee: 10,000 is still good protection. Keep
  it above 5,000; below that (`MIN_CU_RESERVE`) `build()` refuses it
  (`SdkError::ReserveTooSmall`).

**Reading our [benchmarks](https://www.backrun.bot/benchmarks.html).** To keep
the test fair for every program, the results there are with **no reserve**: a
trade that used more than the limit counts as lost. With the reserve on top,
the same budget earns the same or a little more, because those trades are
saved, but the transaction also asks for 15,000 more.

Look up the row of the program's budget, not of the transaction's limit.
200,000 with the reserve is the **200k** row: the transaction asks for 215,000,
but the program still searches with 200,000. **200,000 + 15,000 is not the same
as giving the program 215,000.**

A MULTI has one reserve for the whole transaction, also 15,000 by itself
(`MultiBuilder::compute_reserve`). The total may be 1,400,000 at most
(`ComputeBudget::tx_limit()`).

### The program's budget

A smaller budget means fewer routes priced and smaller sizes; it never means
a blind fire. A budget of 0 is refused (`SdkError::NoSizerBudget`; on chain
43).

### Estimating the budget from your quotes

`Menu::estimate_compute` (and `RouterBuilder::estimate_compute`) turns your
quotes into the first number. It is arithmetic on a small table: no RPC, no
simulation, fast enough for every trade.

```rust
// The routes that quoted a profit. The most profitable one decides, so that one alone is enough.
let quotes = [
    RouteQuote { buy: 1, sell: 0, profit: 4_200_000, bins: 5, ticks: 0 },
    RouteQuote { buy: 0, sell: 1, profit: 900_000, bins: 2, ticks: 0 },
];
let units = builder.estimate_compute(&quotes)?;
let fire = builder
    .compute(ComputeBudget::new(units).with_price(1_000))
    .build()?;
```

| field | what to give |
|---|---|
| `buy`, `sell` | the pools of the route, by their position in the menu |
| `profit` | the quoted profit in base units; the most profitable route decides |
| `bins` | DLMM bins the size takes liquidity from, the active one included |
| `ticks` | initialized ticks the size crosses on Orca, Raydium CLMM and DLMM Pro |

Add pools, token and capital mode before you call it: they are part of the
answer. Set `DammV2Pool::compounding` on a pool whose fee mode is compounding.

What to know:

* The answer never goes below a minimum (150,000 plus an amount for the size
  of the menu), so cheap routes give the same number. `min_profit` and the
  ceiling do not change it.
* It is an estimate, close but not exact, and the reserve covers small misses. It is best on
  DLMM, PumpSwap and DLMM Pro routes. Routes that cross many Orca or Raydium
  CLMM ticks are the least exact.
* `estimate_compute` covers 2-hop menus of 2 to 4 pools, `estimate_cycle`
  bridge menus of exactly 3 pools. Any other menu is refused
  (`SdkError::Estimate`).
* It is for the program's own CU values: a menu that sets `cu_tail` or a CU
  knob is refused.
* The figures are refreshed from time to time. An older SDK keeps working after
  a program upgrade; its estimate may then be slightly off, which the reserve
  covers.

### Estimating a 3-hop cycle

On a menu with a bridge mint, use `estimate_cycle`. Name the pools in trade
order, and what the size crosses on each of them.

```rust
// Pools as added: 0 = base/token, 1 = token/bridge, 2 = base/bridge.
let quotes = [CycleQuote { pools: [0, 1, 2], profit: 4_200_000, steps: [3, 0, 1] }];
let units = builder.estimate_cycle(&quotes)?;
```

| field | what to give |
|---|---|
| `pools` | the three pools in trade order: base > token > bridge > base, or base > bridge > token > base |
| `profit` | the quoted profit in base units; the most profitable cycle decides |
| `steps` | per pool: DLMM bins, the active one included; ticks crossed on Orca, Raydium CLMM and DLMM Pro; 0 on the others |

It holds with the bridge pool walked or priced at spot (`constant_pool`).
Cycles with a PumpSwap cashback coin are the least tested.

### Legacy compute knobs: do not use them

`cu_tail`, `dd_coeffs`, `cl_extra` and `cu_rows` are left from earlier
program builds, when the compute figures were tuned from outside. **We
strongly advise against setting them, and our own bot sends none of them.**
The program now carries its own figures, measured on a very large set of
real trades. One hand-picked number
replaces that. A value that helps the trades you tried usually costs on
the ones you did not: too high, and the program trades smaller or skips; too
low, and the transaction runs out of compute.

They stay in the SDK only because the program still parses them. Setting one
gives a compiler warning, and the estimates refuse such a menu. To give a
trade more room, raise the number in `ComputeBudget::new`; to protect against
an expensive swap, raise `with_reserve`.

### Choosing the limit for 3-hop cycles without a quote

Starting points for `ComputeBudget::new`, by the venues of the cycle. They
come from replaying real mainnet opportunities with 3-pool menus. A trade that
crosses many bins or ticks needs more; at 150,000 or less most cycles do not
fit.

| budget | cycles |
|---|---|
| 200,000 | DAMM v2 + DLMM + DLMM; DAMM v2 + Orca + PumpSwap; DLMM + Raydium CPMM + Raydium CPMM |
| 250,000 | any cycle with DLMM Pro, unless Orca is in it without PumpSwap; DAMM v2 + DLMM + Orca; DAMM v2 + PumpSwap + PumpSwap |
| 300,000 | DLMM + Orca + PumpSwap; DLMM + DLMM + PumpSwap; DLMM + DLMM + Raydium CPMM or CLMM; Orca + PumpSwap + PumpSwap or Raydium CLMM; DAMM v2 + DAMM v2 + DLMM |
| 400,000 | DLMM + DLMM + DLMM; other cycles with Orca or Raydium CLMM |
| 500,000 | DLMM + DLMM + Orca; DLMM + PumpSwap + PumpSwap; DAMM v2 + DAMM v2 + Orca |

Other compute facts:

* Log lines cost compute. `LogLevel::Minimal` keeps the one STATUS line
  that reports the outcome and saves the rest.
* The program account is about 1.23 MB. If you set
  `SetLoadedAccountsDataSizeLimit`, leave room for it plus the pool
  accounts; without that instruction the runtime default is ample.
* MULTI: `per_set_compute_units(n)` is each set's `cu_budget`; the
  transaction limit is `n_sets x n` plus the reserve. Every set gets
  the same number, so use the largest of the sets' estimates.

## Before the first trade

The program creates no accounts. These must exist, or the transaction fails:

| account | if it is missing |
|---|---|
| the payer's token account of the base (wSOL or USDC), also with vault lending | error 0 |
| the payer's token account of the token, and of the bridge mint, under each mint's own token program | error 144 |
| the wSOL / USDC token account of the Pump fee recipient you chose | Pump's error 6027 |

Pump's user volume accumulator does not have to exist. Create token accounts
in an earlier transaction, not in the trade.

## Transaction size: you need a lookup table

A transaction holds 1,232 bytes, and every account named in full takes 32.
Almost no menu fits: two pools take about 1,300 to 1,450 bytes, a bridge about
1,800, four pools about 2,100. `build()` checks the 64-account limit but not
the size. Send a v0 transaction with an address lookup table, where an
account takes 1 byte:

```rust
let table = AddressLookupTableAccount { key: table_address, addresses }; // read from chain
let message = v0::Message::try_compile(&payer, &fire.instructions, &[table], blockhash)?;
let tx = VersionedTransaction::try_new(VersionedMessage::V0(message), &[&keypair])?;
```

Put in the table:

* once for everything: header slots 1 to 10 (your base token account, the five
  fee accounts, the vault's two accounts, the token programs) and each venue's
  program and fixed accounts;
* per pool: the pool, its vaults, oracle, config and extension, the token's
  mint, your token account of it, and the bin or tick arrays near the price.

The payer, the programs your transaction calls directly (this program,
ComputeBudget) and a nonce account must stay outside it. A new entry works
from the next slot on.

## Example

```rust
use backrun_onchain_sdk::*;

let fire = RouterBuilder::new(payer, Base::WSol)
    // mint index 1; its token program is part of the ATA address
    .token(TokenMint::token_2022(token_mint))
    .pool(Pool::Dlmm(DlmmPool {
        lb_pair, token_x_mint: token_mint, token_y_mint: constants::WSOL_MINT,
        reserve_x, reserve_y, oracle,
        bitmap_extension: None,           // Some(pda) when the account exists
        bin_arrays: vec![a0, a1, a2, a3], // around the active bin, both directions
    }))
    .pool(Pool::Pump(PumpPool {
        pool, base_mint: token_mint, quote_mint: constants::WSOL_MINT,
        pool_base_token_account, pool_quote_token_account,
        coin_creator: None, cashback_coin: false, third_party: false, trade_v2: true,
    }))
    // read off Pump's GlobalConfig once; one pair per instruction
    .pump_globals(PumpGlobals { protocol_fee_recipient, buyback_fee_recipient })
    .amount_ceiling(2_000_000_000)   // lamports
    .min_profit(100_000)             // lamports, net of the 10% fee
    .ext(RouterExt {
        log_level: Some(LogLevel::Minimal),
        memo: Some("bot1".into()),   // shows in the STATUS log line
        ..RouterExt::default()
    })
    .capital(CapitalMode::self_funded())
    .compute(ComputeBudget::new(250_000).with_price(1_000))
    .no_fail(false)
    .build()?;

// fire.instructions: [SetComputeUnitLimit, SetComputeUnitPrice, <program ix>]
// (plus the Kamino borrow before and the repay after under CapitalMode::kamino)
// Send it as a v0 transaction with a lookup table (Transaction size).
```

What this lays: header 11, the token's mint block 2, the DLMM block 2, the
Pump block 6 (V2 form, so no V1 extras), the DLMM group 1 + 4 + 4 arrays,
the Pump group 1 + 3: 34 accounts. The data is 35 bytes of core and pool
table plus 3 (log level) and 6 (memo) bytes of extension.

A DLMM Pro pool next to a DLMM pool:

```rust
let ta = |i| pda::dlmm_pro_tick_array(&dpro_pool, i);
let here = pda::dlmm_pro_tick_array_index(tick_current, tick_spacing);
RouterBuilder::new(payer, Base::WSol)
    .token(TokenMint::classic(token))
    .pool(Pool::Dlmm(dlmm_pool))
    .pool(Pool::DlmmPro(DlmmProPool {
        pool: dpro_pool, token_x_mint, token_y_mint, reserve_x, reserve_y,
        oracle: pda::dlmm_pro_oracle(&dpro_pool),
        bitmap_extension: has_ext.then(|| pda::dlmm_pro_bitmap_extension(&dpro_pool)),
        tick_arrays: vec![ta(here - 1), ta(here), ta(here + 1)], // the ones that exist
    }))
    ...
```

A 3-hop menu names the bridge mint and gives one pool of each role, derived
from the pools' mints: D (base/token), I (token/bridge), X (base/bridge).
`token` is the coin you trade, `bridge` the well-known mint between (USDC).
Use `constant_pool` for X only when that pool is very deep for your size: it
saves some compute but ignores the pool's price impact. When in doubt, `pool`:

```rust
RouterBuilder::new(payer, Base::WSol)
    .token(TokenMint::classic(token))
    .bridge(TokenMint::classic(constants::USDC_MINT))
    .pool(Pool::Dlmm(token_wsol_pool))            // D
    .pool(Pool::RaydiumCpmm(token_usdc_pool))     // I
    .constant_pool(Pool::Orca(usdc_wsol_pool))    // X, priced at spot
    ...
```

Pump pools of mixed quotes in one menu: a Pump pool quoted in the base (D or
X) reads the venue block's fee ATAs; one quoted in the bridge mint (I) gets
OWN_QUOTE and its own quote ATAs in its group, both derived by the SDK:

```rust
RouterBuilder::new(payer, Base::WSol)
    .token(TokenMint::classic(token))
    .bridge(TokenMint::classic(constants::USDC_MINT))
    .pool(Pool::Pump(token_wsol_pump))            // D: quote wSOL
    .pool(Pool::Pump(token_usdc_pump))            // I: quote USDC, own ATAs
    .pool(Pool::Dlmm(usdc_wsol_pool))             // X
    .pump_globals(globals)
    ...
```

MULTI, 2 to 4 menus of different tokens in one instruction:

```rust
let fire = MultiBuilder::new(payer, Base::WSol)
    .set(Menu::new().token(TokenMint::classic(a)).pool(..).pool(..).amount_ceiling(..).min_profit(1_000))
    .set(Menu::new().token(TokenMint::classic(b)).pool(..).pool(..).amount_ceiling(..).min_profit(1_000))
    .per_set_compute_units(250_000)
    .capital(CapitalMode::vault())
    .build()?;
```

The MULTI data is `[discriminator a1 2a b8 18 6e f4 28 88][version 2][layout 2]
[flags: b0 no_fail, b1 flash][n_sets][base][0 0 0]`, then per set
`[set_len u8][n_acc u8][that set's router data]`. The accounts are the 11-slot
header once, the union of the sets' venue blocks once (venue-id order; the
Pump V1 extras when any set has a V1 Pump pool), then per set its mint blocks
and pool groups (`n_acc` of them). Every set's own flags must have no_fail and
flash clear, its base must be the instruction's, its `min_profit` at least 1,
and the sets' cu_budgets together at most 1,400,000. Each set is decided on
its own: profitable sets all trade, a set with no route skips, a set that
trades and misses its floor reverts the whole instruction. When no set
traded, the instruction's no_fail decides (clean no-op or 55).

## Logs

Every instruction's first log line identifies the program. With the
Default level the program then writes its ranking and its outcome; Verbose
adds per-pool and per-route lines; Minimal writes only the STATUS line (the
outcome, with your memo); Off writes nothing more. Your memo is printed in
the STATUS line, so a log reader can tell your senders apart.

## What `build()` validates

The pool count and roles, every pool's mints against the base / token /
bridge, the Pump quote rule and the OWN_QUOTE bit, duplicate pools, 1..=8
arrays per array-carrying pool, the token programs, the fee account against
the compiled list, the flag bits per venue, the routed venues (Tessera
refused), the whole account list against the program's own arithmetic
(total, group lengths, venue block lengths), the no-filler / no-repeat rule,
the venue program at every marker, the payer as the only signer, the 64-lock
ceiling, and the wire: every reject the program's parser has (130, 131, 132,
133) and the range checks on cu_budget (43), cu_tail (44), the CU knobs (45,
48, 49, 91..97), the log level and the memo. Every refusal is a typed
`SdkError`.

What `build()` cannot see, because it needs account state: a mint block ATA
that does not exist or carries a delegate (144), a pool owned by another
program (83), a vault that is paused or too small (101, 105), balances.

## Error codes the program can return

`ProgramError::Custom(n)`; the ones a caller can meet:

| n | name | meaning |
|---|---|---|
| 0 | InvalidArgs | malformed arguments; also when the payer's base token account does not exist |
| 3 | Unauthorized | header slot 0 is not a writable signer |
| 40 | NonZeroPadding | a reserved byte is set |
| 42 | InvalidEnumValue | an enum byte out of range |
| 43 | OutOfRangeNumeric | cu_budget is 0 or above 1,400,000 |
| 44 | CuTailOutOfRange | cu_tail nonzero but outside 100..=14,000 |
| 45, 46, 48, 49, 91..97 | LegacyKnobOutOfRange | a legacy compute knob is set and out of its range |
| 47 | RefineItersOutOfRange | refine_iters above 32 |
| 50 | ProfitBelowThreshold | the swaps ran and the gain was below fee + min_profit: reverted |
| 55 | SearchFoundNoArb | no route cleared the floor at sizing; nothing was traded (no_fail clear) |
| 56 | WrongTokenProgramOwner | a profit-critical token account is not owned by the Token program |
| 57 | ProfitAccountDrained | the base ATA ended below where it started |
| 59 | AtaAuthorityGranted | after the swaps one of the payer's ATAs carries a delegate or close authority |
| 82 | PoolStateTooShort | a pool account is shorter than the fields read |
| 83 | PoolOwnerMismatch | a pool account is not owned by its venue program |
| 84 | PumpEffectiveQuoteInvalid | Pump pool effective quote reserves out of range |
| 99 | FeeRecipientMismatch | self-funded: header slot 3 is not one of the compiled fee accounts of the base |
| 101 | VaultPaused | vault lending halted |
| 105 | BorrowExceedsCap | the shortfall exceeds the vault's balance |
| 113 | FireBaseNotPayers | the base (profit) token account is not a token account owned by the payer; checked before any loan or swap |
| 115 | FireAccountOwnerChanged | after the swaps, the base, token or bridge token account is no longer owned by the payer (checked before the fee and the repay) |
| 116 | FirePayerChanged | after the swaps, the payer wallet was assigned to another program or given data |
| 120 | WsolMintNotNative | the guard account is not a wSOL account |
| 122 | LayoutVersionMismatch | MULTI core layout byte is not 2 |
| 123 | FlashModeUnsupported | flash flag neither 0 nor 1 |
| 124 | IntermediateAtaDrained | the token ATA ended below its starting balance |
| 125 | NativeSolDrained | the payer's lamports fell by more than rent across the swaps |
| 126 | BaseNotAllowed | base byte above 1 |
| 127 | VaultBaseMismatch | the vault at slot 4 lends another base than the guard holds |
| 128 | BaseMintMismatch | the guard / fee account's mint is not the base (USDC base) |
| 130 | RouterMalformed | the router wire: version, reserved bit, counts, lengths, tag order, a flag bit the venue does not define, a log level above 3, a bad memo, the derived account total differs from the list, a pin outside the routes |
| 131 | RouterPhaseLimit | a well-formed header asking for more than the program supports (2 or 3 extra mints, more than 4 pools) |
| 132 | RouterUnsupportedTag | an extension tag the program does not carry, or a CU row for a venue without knobs |
| 133 | RouterVenueOff | a venue the deployed build does not route (Tessera V) |
| 134 | RouterBridgeDrained | the bridge ATA ended below its starting balance |
| 135 | RouterBridgeAccounts | the bridge mint block fails its checks |
| 136 | MultiMalformed | the MULTI wire: version, reserved bits, set count, record lengths, account total, a set with no_fail / flash set, another base or min_profit 0, budgets over 1,400,000 |
| 137 | MultiSetLimit | more than 4 sets |
| 139 | LayoutHeaderPin | a header slot 1..10 is not the account the layout names, or slot 3 is not a token account |
| 140 | LayoutWritability | an account's writability differs from the layout (slot 5 follows the flash flag) |
| 142 | LayoutDuplicatePool | the same pool twice |
| 143 | LayoutVenuePin | a venue block account or a group marker is not the expected address |
| 144 | LayoutMintBlock | a mint block fails its checks: mint owner, ATA owner / mint / authority, a delegate or close authority, a repeated mint |

Any other number from the program should not happen: stop and look at it.

A swap that fails inside a venue program surfaces as that program's own
number, which can equal one of ours (the Token program's 1 is insufficient
funds). Read the logs: the FIRST line `Program <address> failed: custom
program error: 0x..` names the program the number belongs to.

### What to do with an error

The crate has both tables. Give `read_failure` the log lines of the failed
transaction:

```rust
if let Some(f) = read_failure(&logs) {
    match f.action() {
        Action::Forget => {}                                  // no arbitrage left
        Action::DropPool | Action::BanPool => skip(&quote),
        Action::MoreCompute => raise_reserve(),
        Action::FixSetup | Action::FixBuild | Action::Alert => stop(f), // f.program, f.reason
        Action::SmallerCeiling | Action::UseOwnFunds | Action::NotOurs => { /* .. */ }
    }
}
```

It knows a DEX's error from the program's own. `program_code(n)` explains one
of the program's numbers: name, meaning and action. None from `read_failure`
means that no program failed: the transaction landed or never ran.

| what | codes | do |
|---|---|---|
| No trade, the normal case | 55, 50, 57 | forget it; you paid the transaction fee only |
| The pool | 84; a venue's own error | drop the quote; stop using the pool if it repeats |
| Your setup | 0, 144 (a missing token account), 56, 113 | fix it and build again |
| The vault holds too little | 105 | use a smaller ceiling; not expected when the program sizes the trade |
| Out of compute | no code: `Computational budget exceeded` or `exceeded CUs meter` in the log | raise the reserve (`with_reserve`), then the budget |
| Your build | 3, 40..49, 82, 83, 91..97, 99, 120, 122, 123, 126..128, 130..133, 135..137, 139..143 | a bug, or an SDK older than the program: do not retry |
| Vault lending is off | 101 | use your own funds for now |
| A pool or token that misbehaves | 59, 115, 116, 124, 125, 134 | reverted, nothing lost; never use that pool again |
| Should not happen | any other | stop and look at it |

A transaction that fails changes nothing but the fee it paid.

## Tests

`cargo test` checks the compute estimates, and the error table against real
logs of the deployed program.

## License

Apache-2.0, see [LICENSE](LICENSE). It covers this SDK only, not the on-chain
program.
