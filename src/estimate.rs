//! How much compute a fire needs, from your own quotes: `estimate_compute`
//! for 2-hop routes, `estimate_cycle` for the 3-hop cycles of a bridge menu.
//!
//! Arithmetic on a small table: no RPC, no simulation. For every pair of the
//! menu, in both directions, you give what your quoter already knows (the
//! profit, the DLMM bins and the ticks the size crosses); the answer is the
//! number for `ComputeBudget::new`.
//!
//! The table is refreshed from time to time; on a newer program build it may be
//! slightly off. It is an estimate: rounded, close, and to be used with the reserve that
//! `ComputeBudget::new` adds.

use crate::capital::CapitalMode;
use crate::compute::DEFAULT_CU_RESERVE;
use crate::constants::{CU_BUDGET_MAX, SPL_TOKEN_2022};
use crate::error::{Result, SdkError};
use crate::router::{Menu, TokenMint};
use crate::venues::Pool;

#[path = "estimate_table.rs"]
mod table;

/// The least the estimate starts from, however cheap the route.
const FLOOR: u32 = 150_000;
/// What comes on top for a menu of 2, 3 and 4 pools: the program prices the
/// other routes too.
const BY_POOLS: [u32; 3] = [10_000, 30_000, 40_000];
/// The highest answer: with the automatic reserve it is the transaction's
/// ceiling.
const MOST: u32 = CU_BUDGET_MAX as u32 - DEFAULT_CU_RESERVE;
/// The vault's repayment (CapitalMode::vault).
const VAULT: u32 = 6_000;
/// The least for a cycle with a Token-2022 Orca pool and another tick pool.
const TOKEN_2022_ORCA_CYCLE: u32 = 420_000;

/// The venue form of a leg as the table names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Leg {
    Dlmm,
    PumpV1,
    PumpV2,
    DammV2,
    Orca,
    RaydiumV4,
    RaydiumCpmm,
    RaydiumClmm,
    DlmmPro,
}

/// Your quote of one route at its best size: buy the token on menu pool
/// `buy`, sell it on menu pool `sell` (indexes in the order the pools were
/// added).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RouteQuote {
    pub buy: usize,
    pub sell: usize,
    /// Quoted profit in base units; the most profitable route decides.
    pub profit: u64,
    /// DLMM bins the size takes liquidity from, both legs together (the
    /// active bin counts: a trade inside it is 1). 0 without a DLMM leg.
    pub bins: u32,
    /// Initialized ticks the size crosses on Orca, Raydium CLMM and DLMM Pro
    /// legs, both legs together. A trade inside the current range is 0.
    pub ticks: u32,
}

/// Your quote of one 3-hop cycle at its best size, on a menu with a bridge
/// mint. `pools` are menu indexes in trade order: base > token > bridge >
/// base, or base > bridge > token > base.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CycleQuote {
    pub pools: [usize; 3],
    /// Quoted profit in base units; the most profitable cycle decides.
    pub profit: u64,
    /// What the size crosses on each pool, in the order of `pools`. DLMM: bins
    /// it takes liquidity from, the active one included. Orca, Raydium CLMM
    /// and DLMM Pro: initialized ticks crossed. Any other pool: ignored.
    pub steps: [u32; 3],
}

fn leg(p: &Pool, index: usize) -> Result<Leg> {
    Ok(match p {
        Pool::Dlmm(_) => Leg::Dlmm,
        Pool::Pump(p) if p.trade_v2 && !p.cashback_coin => Leg::PumpV2,
        Pool::Pump(_) => Leg::PumpV1,
        Pool::DammV2(_) => Leg::DammV2,
        Pool::Orca(_) => Leg::Orca,
        Pool::RaydiumV4(_) => Leg::RaydiumV4,
        Pool::RaydiumCpmm(_) => Leg::RaydiumCpmm,
        Pool::RaydiumClmm(_) => Leg::RaydiumClmm,
        Pool::DlmmPro(_) => Leg::DlmmPro,
        Pool::Tessera(_) => return Err(SdkError::VenueOff { index, venue: p.venue() as u8 }),
    })
}

impl Menu {
    /// The compute this menu needs to trade the best of `quotes` in full.
    /// Pass it to `ComputeBudget::new`, which adds the reserve.
    ///
    /// Give every pair of the menu in both directions that quoted a profit:
    /// the most profitable one decides, and a route you leave out cannot.
    ///
    /// 2-hop menus only: a menu with a bridge mint is refused
    /// (`SdkError::Estimate`; use `estimate_cycle`), as is one with its own CU
    /// knobs set, which the table does not know. Capped so that it fits a transaction with the reserve.
    pub fn estimate_compute(&self, quotes: &[RouteQuote], capital: &CapitalMode) -> Result<u32> {
        let bad = |what: &str| Err(SdkError::Estimate(what.into()));
        let n = self.pools.len();
        if !(2..=4).contains(&n) {
            return Err(SdkError::PoolCount(n));
        }
        if self.bridge.is_some() {
            return bad("the menu has a bridge mint; use estimate_cycle");
        }
        self.own_knobs()?;
        let token_2022 = self.token.ok_or(SdkError::NoTokenMint)?.token_program == SPL_TOKEN_2022;
        let mut best: Option<(u64, u32)> = None;
        for q in quotes {
            if q.buy >= n || q.sell >= n || q.buy == q.sell {
                return bad("a quote names a pool that is not in the menu, or the same pool twice");
            }
            let cost = self.route_cost(q, token_2022)?;
            // Equal profits: the dearer route decides.
            if q.profit > 0 && best.map_or(true, |b| (q.profit, cost) > b) {
                best = Some((q.profit, cost));
            }
        }
        let Some((_, cost)) = best else {
            return bad("no quote with a profit");
        };
        let vault = if capital.flash_on() { VAULT } else { 0 };
        let units = cost.saturating_add(vault).max(FLOOR).saturating_add(BY_POOLS[n - 2]);
        Ok(units.min(MOST))
    }

    /// The compute a bridge menu needs to trade the best of `quotes` in full:
    /// `estimate_compute` for 3-hop cycles. Same use: pass it to
    /// `ComputeBudget::new`, which adds the reserve.
    ///
    /// Menus of exactly 3 pools, one of each role. It holds with the bridge
    /// pool walked (`pool`) or priced at spot (`constant_pool`).
    pub fn estimate_cycle(&self, quotes: &[CycleQuote], capital: &CapitalMode) -> Result<u32> {
        let bad = |what: &str| Err(SdkError::Estimate(what.into()));
        let Some(bridge) = self.bridge else {
            return bad("the menu has no bridge mint; use estimate_compute");
        };
        if self.pools.len() != 3 {
            return bad("cycles are estimated on menus of exactly 3 pools");
        }
        self.own_knobs()?;
        let token = self.token.ok_or(SdkError::NoTokenMint)?;
        let mut best: Option<(u64, u32)> = None;
        for q in quotes {
            if q.pools.iter().any(|&p| p >= 3) {
                return bad("a quote names a pool that is not in the menu");
            }
            // (holds the token, holds the bridge) along the cycle.
            let role = |p: usize| {
                let (a, b) = self.pools[p].pool.sides();
                (a == token.mint || b == token.mint, a == bridge.mint || b == bridge.mint)
            };
            let (d, i, x) = ((true, false), (true, true), (false, true));
            let roles = q.pools.map(role);
            if roles != [d, i, x] && roles != [x, i, d] {
                return bad("a quote's pools are not a cycle: base/token, token/bridge, base/bridge, or the reverse");
            }
            let cost = self.cycle_cost(q, &token, &bridge, capital.flash_on())?;
            if q.profit > 0 && best.map_or(true, |b| (q.profit, cost) > b) {
                best = Some((q.profit, cost));
            }
        }
        match best {
            Some((_, cost)) => Ok(cost.min(MOST)),
            None => bad("no quote with a profit"),
        }
    }

    /// The table holds for the program's own CU values.
    #[allow(deprecated)]
    fn own_knobs(&self) -> Result<()> {
        let e = &self.ext;
        if self.cu_tail != 0 || e.dd_coeffs.is_some() || e.cl_extra.is_some() || !e.cu_rows.is_empty() {
            return Err(SdkError::Estimate("the menu sets its own CU knobs; the table holds for the program's own values".into()));
        }
        Ok(())
    }

    /// One figure a pool, plus what the size crosses on it, a Token-2022 mint,
    /// and more when two or more tick pools are walked together.
    fn cycle_cost(&self, q: &CycleQuote, token: &TokenMint, bridge: &TokenMint, vault: bool) -> Result<u32> {
        let is_2022 = |m: &TokenMint, p: &Pool| {
            let (a, b) = p.sides();
            m.token_program == SPL_TOKEN_2022 && (a == m.mint || b == m.mint)
        };
        let mut legs = [(Leg::Dlmm, false); 3];
        for (k, &p) in q.pools.iter().enumerate() {
            let pool = &self.pools[p].pool;
            legs[k] = (leg(pool, p)?, is_2022(token, pool) || is_2022(bridge, pool));
        }
        let has = |v: Leg| legs.iter().any(|l| l.0 == v);
        let tick_pools = legs.iter().filter(|l| matches!(l.0, Leg::Orca | Leg::RaydiumClmm | Leg::DlmmPro)).count();
        let per_bin = if tick_pools >= 2 { 22_000 } else { 10_000 };
        let mut cost = [0u32, 0, 4_000, 14_000][tick_pools];
        if has(Leg::Orca) && has(Leg::RaydiumClmm) {
            cost += 30_000;
        }
        for (k, &(v, t22)) in legs.iter().enumerate() {
            // (the pool, a bin or tick crossed, a Token-2022 mint)
            let (pool, step, extra) = match v {
                Leg::Dlmm => (52_000, per_bin, 4_000),
                Leg::PumpV1 => (110_000, 0, 0),
                Leg::PumpV2 => (70_000, 0, 0),
                Leg::DammV2 => {
                    let compounding = matches!(&self.pools[q.pools[k]].pool, Pool::DammV2(d) if d.compounding);
                    (if compounding { 67_000 } else { 56_000 }, 0, 4_000)
                }
                Leg::Orca => (56_000, 23_000, 54_000),
                Leg::RaydiumV4 => (49_000, 0, 0),
                Leg::RaydiumCpmm => (57_000, 0, 4_000),
                Leg::RaydiumClmm => (89_000, 37_000, 4_000),
                Leg::DlmmPro => (69_000, 12_000, 4_000),
            };
            cost = cost.saturating_add(pool).saturating_add(q.steps[k].saturating_mul(step));
            if t22 {
                cost = cost.saturating_add(extra);
            }
        }
        let vault = if vault { VAULT } else { 0 };
        let need = cost.saturating_add(vault).max(FLOOR).saturating_add(BY_POOLS[1]);
        let dear = tick_pools >= 2 && legs.iter().any(|l| l.0 == Leg::Orca && l.1);
        Ok(if dear { need.max(TOKEN_2022_ORCA_CYCLE) } else { need })
    }

    fn route_cost(&self, q: &RouteQuote, token_2022: bool) -> Result<u32> {
        let (a, b) = (&self.pools[q.buy].pool, &self.pools[q.sell].pool);
        let (la, lb) = (leg(a, q.buy)?, leg(b, q.sell)?);
        let [route, bin, tick, t22, compounding] = table::ROUTES
            .iter()
            .find(|r| r.0 == la && r.1 == lb)
            .map(|r| r.2)
            .ok_or_else(|| SdkError::Estimate(format!("no table row for {la:?} > {lb:?}")))?;
        let mut cost = route.saturating_add(bin.saturating_mul(q.bins)).saturating_add(tick.saturating_mul(q.ticks));
        if token_2022 {
            cost = cost.saturating_add(t22);
        }
        if [a, b].iter().any(|p| matches!(p, Pool::DammV2(d) if d.compounding)) {
            cost = cost.saturating_add(compounding);
        }
        Ok(cost.saturating_add(999) / 1_000 * 1_000)
    }
}
