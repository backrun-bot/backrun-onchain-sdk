//! From pool state and a quote to the instructions of one trade.
//!
//!     cargo run --example build_trade
//!
//! The addresses are made up; in a bot they come from the pool accounts you
//! read. Nothing is sent.

use backrun_onchain_sdk::*;

/// Settings you choose.
const CEILING: u64 = 200_000_000_000; // most to trade, in lamports; a smaller balance just trades less
const MIN_PROFIT: u64 = 1_000_000; // after the program's 10% fee, before your priority fee
const PRICE: u64 = 10_000; // micro-lamports per compute unit

fn main() -> Result<()> {
    let payer = Pubkey::new_unique();
    // A Token-2022 coin: the mint account's owner says which program.
    let coin = TokenMint::token_2022(Pubkey::new_unique());
    let usdc = TokenMint::classic(constants::USDC_MINT);

    // ---- two pools: buy on DLMM, sell on PumpSwap
    let dlmm = dlmm(coin.mint, constants::WSOL_MINT);
    let two = RouterBuilder::new(payer, Base::WSol)
        .token(coin)
        .pool(dlmm.clone()) // menu position 0
        .pool(pump(coin.mint)) // menu position 1
        .pump_globals(pump_globals())
        .amount_ceiling(CEILING)
        .min_profit(MIN_PROFIT)
        .capital(CapitalMode::vault());
    // Your quote: 3 DLMM bins, the active one included. No ticks on this route.
    let units = two.estimate_compute(&[RouteQuote { buy: 0, sell: 1, profit: 5_000_000, bins: 3, ticks: 0 }])?;
    show("two pools", &finish(two, units)?);

    // ---- a bridge: wSOL > coin > USDC > wSOL
    let bridge = RouterBuilder::new(payer, Base::WSol)
        .token(coin)
        .bridge(usdc)
        .pool(pump(coin.mint)) // 0: base / token
        .pool(self::dlmm(coin.mint, usdc.mint)) // 1: token / bridge
        .pool(orca(constants::WSOL_MINT, usdc.mint)) // 2: base / bridge
        .pump_globals(pump_globals())
        .amount_ceiling(CEILING)
        .min_profit(MIN_PROFIT)
        .capital(CapitalMode::self_funded());
    // One number per pool, in the order of `pools`: bins on DLMM, ticks on Orca, 0 on PumpSwap.
    let units = bridge.estimate_cycle(&[CycleQuote { pools: [0, 1, 2], profit: 9_000_000, steps: [0, 5, 1] }])?;
    show("bridge", &finish(bridge, units)?);
    Ok(())
}

/// The same for every trade: the estimate (15,000 are added on top of it by
/// `ComputeBudget::new`), a priority fee, and
/// fail instead of landing when there is no arbitrage.
fn finish(b: RouterBuilder, units: u32) -> Result<BuiltFire> {
    b.compute(ComputeBudget::new(units).with_price(PRICE)).no_fail(false).build()
}

fn show(name: &str, fire: &BuiltFire) {
    println!("{name}: {} instructions, {} accounts in ours", fire.instructions.len(), fire.program_instruction().accounts.len());
}

/// Meteora DLMM: every field but the last two is in the pool account.
fn dlmm(x: Pubkey, y: Pubkey) -> Pool {
    Pool::Dlmm(DlmmPool {
        lb_pair: Pubkey::new_unique(),
        token_x_mint: x,
        token_y_mint: y,
        reserve_x: Pubkey::new_unique(),
        reserve_y: Pubkey::new_unique(),
        oracle: Pubkey::new_unique(),
        bitmap_extension: None, // Some(address) when that account exists
        bin_arrays: (0..5).map(|_| Pubkey::new_unique()).collect(), // around the active bin, both sides
    })
}

/// PumpSwap: fields of the pool account, and two flags worked out from them.
fn pump(coin: Pubkey) -> Pool {
    let creator = Pubkey::new_unique(); // the account's `creator`, not `coin_creator`
    let coin_creator = Pubkey::new_unique();
    let (quote_mint, cashback_coin) = (constants::WSOL_MINT, false);
    Pool::Pump(PumpPool {
        pool: Pubkey::new_unique(),
        base_mint: coin,
        quote_mint,
        pool_base_token_account: Pubkey::new_unique(),
        pool_quote_token_account: Pubkey::new_unique(),
        coin_creator: (coin_creator != Pubkey::default()).then_some(coin_creator),
        cashback_coin,
        third_party: pda::pump_is_third_party(&creator, &coin),
        trade_v2: !cashback_coin && (quote_mint == constants::WSOL_MINT || quote_mint == constants::USDC_MINT),
    })
}

fn orca(a: Pubkey, b: Pubkey) -> Pool {
    let whirlpool = Pubkey::new_unique();
    Pool::Orca(OrcaPool {
        whirlpool,
        token_mint_a: a,
        token_mint_b: b,
        token_vault_a: Pubkey::new_unique(),
        token_vault_b: Pubkey::new_unique(),
        oracle: pda::orca_oracle(&whirlpool), // always, also when it does not exist
        tick_arrays: (0..5).map(|_| Pubkey::new_unique()).collect(), // centred on the current tick
    })
}

/// From Pump's GlobalConfig account: one of 8 and one of 8. Pick recipients
/// whose own wSOL token account exists.
fn pump_globals() -> PumpGlobals {
    PumpGlobals { protocol_fee_recipient: Pubkey::new_unique(), buyback_fee_recipient: Pubkey::new_unique() }
}
