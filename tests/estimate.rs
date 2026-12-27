//! The compute estimate and the reserve.
#![allow(deprecated)] // the refusal of the legacy knobs is tested

use backrun_onchain_sdk::constants::WSOL_MINT;
use backrun_onchain_sdk::*;
use solana_pubkey::Pubkey;

fn pk(n: u8) -> Pubkey {
    Pubkey::new_from_array([n; 32])
}
const TOKEN: u8 = 9;

fn dlmm(n: u8) -> Pool {
    Pool::Dlmm(DlmmPool {
        lb_pair: pk(n), token_x_mint: pk(TOKEN), token_y_mint: WSOL_MINT, reserve_x: pk(n + 1), reserve_y: pk(n + 2), oracle: pk(n + 3),
        bitmap_extension: None, bin_arrays: vec![pk(n + 4)],
    })
}
fn pump(n: u8, trade_v2: bool) -> Pool {
    Pool::Pump(PumpPool {
        pool: pk(n), base_mint: pk(TOKEN), quote_mint: WSOL_MINT, pool_base_token_account: pk(n + 1), pool_quote_token_account: pk(n + 2),
        coin_creator: None, cashback_coin: false, third_party: false, trade_v2,
    })
}
fn damm(n: u8, compounding: bool) -> Pool {
    Pool::DammV2(DammV2Pool { pool: pk(n), token_a_mint: pk(TOKEN), token_b_mint: WSOL_MINT, token_a_vault: pk(n + 1), token_b_vault: pk(n + 2), compounding })
}
fn q(buy: usize, sell: usize, profit: u64, bins: u32) -> RouteQuote {
    RouteQuote { buy, sell, profit, bins, ticks: 0 }
}
fn builder(pools: Vec<Pool>) -> RouterBuilder {
    let g = PumpGlobals { protocol_fee_recipient: pk(200), buyback_fee_recipient: pk(201) };
    let b = RouterBuilder::new(pk(1), Base::WSol).token(TokenMint::classic(pk(TOKEN))).pump_globals(g).amount_ceiling(1_000_000).min_profit(1);
    pools.into_iter().fold(b, |b, p| b.pool(p))
}
fn limit_of(f: &BuiltFire) -> u32 {
    u32::from_le_bytes(f.instructions[0].data[1..5].try_into().unwrap())
}
fn told(f: &BuiltFire) -> u32 {
    u32::from_le_bytes(f.program_instruction().data[5..9].try_into().unwrap())
}

#[test]
fn estimate_to_transaction() {
    let b = builder(vec![dlmm(20), pump(40, true)]);
    let units = b.estimate_compute(&[q(1, 0, 100, 5), q(0, 1, 50, 30)]).unwrap();
    assert_eq!(units, 166_000);
    let fire = b.compute(ComputeBudget::new(units)).build().unwrap();
    assert_eq!((told(&fire), limit_of(&fire)), (166_000, 181_000));
}

#[test]
fn what_moves_the_estimate() {
    let e = |pools: Vec<Pool>, qs: &[RouteQuote]| builder(pools).estimate_compute(qs).unwrap();
    let two = || vec![dlmm(20), pump(40, true)];
    // A cheap route starts from the floor.
    assert_eq!(e(two(), &[q(1, 0, 1, 1)]), 160_000);
    // The profitable route decides, not the first or the dearest.
    assert_eq!(e(two(), &[q(0, 1, 50, 30), q(1, 0, 100, 5)]), 166_000);
    assert!(e(two(), &[q(0, 1, 101, 30), q(1, 0, 100, 5)]) > 300_000);
    // More bins, V1 instead of V2, more pools, the vault, compounding: dearer.
    assert!(e(two(), &[q(1, 0, 1, 10)]) > 166_000);
    assert!(e(vec![dlmm(20), pump(40, false)], &[q(1, 0, 1, 5)]) > 166_000);
    assert_eq!(e(vec![dlmm(20), pump(40, true), dlmm(60)], &[q(1, 0, 1, 5)]), 186_000);
    assert_eq!(e(vec![dlmm(20), pump(40, true), dlmm(60), dlmm(80)], &[q(1, 0, 1, 5)]), 196_000);
    assert_eq!(builder(two()).capital(CapitalMode::vault()).estimate_compute(&[q(1, 0, 1, 5)]).unwrap(), 172_000);
    let d = |c| e(vec![dlmm(20), damm(40, c)], &[q(0, 1, 1, 12)]);
    assert!(d(true) > d(false));
    // Never over what a transaction with its reserve can hold.
    assert_eq!(e(two(), &[q(1, 0, 1, u32::MAX)]), 1_385_000);
    assert!(builder(two()).compute(ComputeBudget::new(1_385_000)).build().is_ok());
}

#[test]
fn every_routed_pair_has_a_row() {
    let orca = |n: u8| Pool::Orca(OrcaPool { whirlpool: pk(n), token_mint_a: pk(TOKEN), token_mint_b: WSOL_MINT, token_vault_a: pk(n), token_vault_b: pk(n), oracle: pk(n), tick_arrays: vec![pk(n)] });
    let v4 = |n: u8| Pool::RaydiumV4(RaydiumV4Pool { amm: pk(n), coin_mint: pk(TOKEN), pc_mint: WSOL_MINT, coin_vault: pk(n), pc_vault: pk(n) });
    let cpmm = |n: u8| Pool::RaydiumCpmm(RaydiumCpmmPool { pool: pk(n), amm_config: pk(n), token_0_mint: pk(TOKEN), token_1_mint: WSOL_MINT, token_0_vault: pk(n), token_1_vault: pk(n), observation: pk(n) });
    let clmm = |n: u8| Pool::RaydiumClmm(RaydiumClmmPool { pool_state: pk(n), amm_config: pk(n), token_mint_0: pk(TOKEN), token_mint_1: WSOL_MINT, token_vault_0: pk(n), token_vault_1: pk(n), observation: pk(n), tickarray_bitmap_extension: None, tick_arrays: vec![pk(n)] });
    let dpro = |n: u8| Pool::DlmmPro(DlmmProPool { pool: pk(n), token_x_mint: pk(TOKEN), token_y_mint: WSOL_MINT, reserve_x: pk(n), reserve_y: pk(n), oracle: pk(n), bitmap_extension: None, tick_arrays: vec![pk(n)] });
    let mk = |n: u8| vec![dlmm(n), pump(n, false), pump(n, true), damm(n, false), orca(n), v4(n), cpmm(n), clmm(n), dpro(n)];
    for a in mk(20) {
        for b in mk(60) {
            let quote = RouteQuote { buy: 0, sell: 1, profit: 1, bins: 3, ticks: 2 };
            for t in [TokenMint::classic(pk(TOKEN)), TokenMint::token_2022(pk(TOKEN))] {
                let u = builder(vec![a.clone(), b.clone()]).token(t).estimate_compute(&[quote]).unwrap();
                assert!((160_000..=300_000).contains(&u), "{:?} > {:?}: {u}", a.venue(), b.venue());
            }
        }
    }
}

#[test]
fn refusals() {
    let b = builder(vec![dlmm(20), pump(40, true)]);
    let est = |b: &RouterBuilder, qs: &[RouteQuote]| b.estimate_compute(qs);
    assert!(matches!(est(&b, &[]), Err(SdkError::Estimate(_))));
    assert!(matches!(est(&b, &[q(1, 0, 0, 5)]), Err(SdkError::Estimate(_))));
    assert!(matches!(est(&b, &[q(0, 0, 1, 5)]), Err(SdkError::Estimate(_))));
    assert!(matches!(est(&b, &[q(0, 2, 1, 5)]), Err(SdkError::Estimate(_))));
    assert!(matches!(est(&b.clone().cu_tail(1_000), &[q(1, 0, 1, 5)]), Err(SdkError::Estimate(_))));
    assert!(matches!(est(&b.clone().bridge(TokenMint::classic(pk(8))), &[q(1, 0, 1, 5)]), Err(SdkError::Estimate(_))));
    let over = b.compute(ComputeBudget::new(1_390_000).with_reserve(15_000)).build();
    assert!(matches!(over, Err(SdkError::ComputeOverCeiling(1_405_000))));
}

#[test]
fn multi_reserve_is_added_once() {
    let menu = |t: u8, n: u8| {
        let side = |p: u8| Pool::DammV2(DammV2Pool { pool: pk(p), token_a_mint: pk(t), token_b_mint: WSOL_MINT, token_a_vault: pk(p + 1), token_b_vault: pk(p + 2), compounding: false });
        Menu::new().token(TokenMint::classic(pk(t))).pool(side(n)).pool(side(n + 5)).amount_ceiling(1).min_profit(1)
    };
    let fire = MultiBuilder::new(pk(1), Base::WSol).set(menu(9, 20)).set(menu(10, 40)).per_set_compute_units(200_000);
    assert_eq!(limit_of(&fire.build().unwrap()), 415_000);
    assert_eq!(limit_of(&fire.clone().compute_reserve(30_000).build().unwrap()), 430_000);
    assert!(matches!(fire.compute_reserve(4_999).build(), Err(SdkError::ReserveTooSmall(4_999))));
}

#[test]
fn the_reserve_is_automatic_and_has_a_minimum() {
    let b = |c: ComputeBudget| builder(vec![dlmm(20), pump(40, true)]).compute(c).build();
    let both = |c| b(c).map(|f| (told(&f), limit_of(&f))).unwrap();
    let c = ComputeBudget::new(235_000);
    assert_eq!(both(c), (235_000, 250_000));
    // The caller's number replaces the automatic one; the program's budget stays.
    assert_eq!(both(c.with_reserve(25_000)), (235_000, 260_000));
    assert_eq!(both(c.with_reserve(MIN_CU_RESERVE)), (235_000, 240_000));
    for low in [0, 4_999] {
        assert!(matches!(b(c.with_reserve(low)), Err(SdkError::ReserveTooSmall(n)) if n == low));
    }
}

const BRIDGE: u8 = 8;
/// D (base/token), I (token/bridge), X (base/bridge), the mints as given.
fn cycle(d: Pool, i: Pool, x: Pool, token: TokenMint) -> RouterBuilder {
    builder(vec![d, i, x]).token(token).bridge(TokenMint::classic(pk(BRIDGE)))
}
fn dlmm_of(n: u8, x: Pubkey, y: Pubkey) -> Pool {
    Pool::Dlmm(DlmmPool { lb_pair: pk(n), token_x_mint: x, token_y_mint: y, reserve_x: pk(n + 1), reserve_y: pk(n + 2), oracle: pk(n + 3), bitmap_extension: None, bin_arrays: vec![pk(n + 4)] })
}
fn orca_of(n: u8, a: Pubkey, b: Pubkey) -> Pool {
    Pool::Orca(OrcaPool { whirlpool: pk(n), token_mint_a: a, token_mint_b: b, token_vault_a: pk(n + 1), token_vault_b: pk(n + 2), oracle: pk(n + 3), tick_arrays: vec![pk(n + 4)] })
}
fn dpro_of(n: u8, x: Pubkey, y: Pubkey) -> Pool {
    Pool::DlmmPro(DlmmProPool { pool: pk(n), token_x_mint: x, token_y_mint: y, reserve_x: pk(n + 1), reserve_y: pk(n + 2), oracle: pk(n + 3), bitmap_extension: None, tick_arrays: vec![pk(n + 4)] })
}
fn c(pools: [usize; 3], profit: u64, steps: [u32; 3]) -> CycleQuote {
    CycleQuote { pools, profit, steps }
}

#[test]
fn a_cycle_adds_up_its_pools_and_steps() {
    let (t, b) = (pk(TOKEN), pk(BRIDGE));
    let classic = TokenMint::classic(t);
    let m = cycle(pump(40, true), dlmm_of(60, t, b), orca_of(80, WSOL_MINT, b), classic);
    let want = 70_000 + 52_000 + 2 * 10_000 + 56_000 + 23_000 + 30_000;
    assert_eq!(m.estimate_cycle(&[c([0, 1, 2], 5, [0, 2, 1])]).unwrap(), want);
    // The reverse cycle: the steps follow their pools. A step on a pool
    // without bins or ticks does not count. The profitable quote decides.
    assert_eq!(m.estimate_cycle(&[c([2, 1, 0], 5, [1, 2, 9]), c([0, 1, 2], 4, [0, 50, 1])]).unwrap(), want);
    assert_eq!(m.clone().capital(CapitalMode::vault()).estimate_cycle(&[c([0, 1, 2], 5, [0, 2, 1])]).unwrap(), want + 6_000);
    // PumpSwap V1 against V2.
    let v1 = cycle(pump(40, false), dlmm_of(60, t, b), orca_of(80, WSOL_MINT, b), classic);
    assert_eq!(v1.estimate_cycle(&[c([0, 1, 2], 5, [0, 2, 1])]).unwrap(), want + 40_000);
    // Two tick pools: a bin costs more, and a Token-2022 Orca pool has its floor.
    let two = |t: TokenMint| cycle(dlmm(20), orca_of(60, pk(TOKEN), b), dpro_of(80, WSOL_MINT, b), t);
    let one = [c([0, 1, 2], 1, [2, 1, 0])];
    assert_eq!(two(classic).estimate_cycle(&one).unwrap(), 4_000 + 52_000 + 44_000 + 56_000 + 23_000 + 69_000 + 30_000);
    assert_eq!(two(TokenMint::token_2022(t)).estimate_cycle(&one).unwrap(), 420_000);
    assert_eq!(m.estimate_cycle(&[c([0, 1, 2], 1, [0, u32::MAX, 0])]).unwrap(), 1_385_000);
}

#[test]
fn a_cycle_estimate_builds() {
    let (t, b) = (pk(TOKEN), pk(BRIDGE));
    let m = cycle(dlmm(20), dlmm_of(60, t, b), orca_of(80, WSOL_MINT, b), TokenMint::classic(t));
    let units = m.estimate_cycle(&[c([0, 1, 2], 5, [1, 1, 0])]).unwrap();
    let fire = m.compute(ComputeBudget::new(units)).build().unwrap();
    assert_eq!((told(&fire), limit_of(&fire)), (units, units + 15_000));
}

#[test]
fn cycle_refusals() {
    let (t, b) = (pk(TOKEN), pk(BRIDGE));
    let m = cycle(dlmm(20), dlmm_of(60, t, b), orca_of(80, WSOL_MINT, b), TokenMint::classic(t));
    let ok = [c([0, 1, 2], 1, [1, 1, 0])];
    let no = |r: Result<u32>| assert!(matches!(r, Err(SdkError::Estimate(_))), "{r:?}");
    assert!(m.estimate_cycle(&ok).is_ok());
    no(m.estimate_cycle(&[]));
    no(m.estimate_cycle(&[c([0, 1, 2], 0, [1, 1, 0])]));
    no(m.estimate_cycle(&[c([0, 1, 3], 1, [1, 1, 0])]));
    no(m.estimate_cycle(&[c([1, 0, 2], 1, [1, 1, 0])])); // not a cycle
    no(m.estimate_cycle(&[c([0, 1, 1], 1, [1, 1, 0])]));
    no(m.clone().cu_tail(1_000).estimate_cycle(&ok));
    no(m.clone().pool(dlmm(100)).estimate_cycle(&ok)); // 4 pools
    no(m.estimate_compute(&[q(0, 1, 1, 1)]));
    no(builder(vec![dlmm(20), pump(40, true)]).estimate_cycle(&ok));
}
