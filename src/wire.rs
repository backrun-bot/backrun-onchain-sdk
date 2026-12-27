//! The router instruction data (opcode 0xA2, core version 4).
//!
//! The deployed program parses exactly this wire. Version 3 is refused.
//!
//!   [0xA2][core 26 B][pool table 4 B x n_pools][extension block iff flags b2]
//!
//! Core: version u8 (4), flags u8 (b0 no_fail, b1 flash loan, b2 extension
//! follows, b4 fixed size; the rest zero), shape u8 (bits 0-3 n_pools, bits
//! 4-5 extra mints, bits 6-7 max legs - 1), base u8 (0 wSOL, 1 USDC),
//! cu_budget u32, min_profit u64, amount_ceiling u64, cu_tail u16.
//!
//! Pool descriptor: venue u8, flags u8, n_dyn u8, mints u8 (lo nibble | hi
//! nibble << 4 of the pair's mint indexes: 0x10 D, 0x20 X, 0x21 I).
//!
//! The encoder refuses what the program refuses (RouterMalformed 130,
//! RouterPhaseLimit 131, RouterUnsupportedTag 132, RouterVenueOff 133, and
//! the range checks 43..49 / 91..97 on cu_budget, cu_tail and the CU knobs)
//! so a bad header fails here instead of burning a signature.

use crate::error::{Result, SdkError};
use crate::layout::{flags_allowed, has_dyn, plan_v2, venue_known, venue_routed, FLAG_CONSTANT, PUMP_FLAG_OWN_QUOTE};
use crate::constants::{
    CU_BUDGET_MAX, CU_KNOB_PER_STEP_MIN, CU_KNOB_UNITS_MAX, CU_KNOB_UNITS_MIN, MEMO_MAX, ROUTER_MAX_LEN, ROUTER_OPCODE,
    ROUTER_VERSION, TAG_MEMO,
};

pub const CORE_LEN: usize = 26;
const ANCILLARY_MAX: usize = 16;

pub const F_NO_FAIL: u8 = 1 << 0;
pub const F_FLASH_LOAN: u8 = 1 << 1;
pub const F_EXT: u8 = 1 << 2;
pub const F_FIXED_SIZE: u8 = 1 << 4;
/// Byte offset of the core flags inside the instruction data (after the opcode).
pub const FLAGS_BYTE: usize = 2;

const TAG_ROUTE_PIN: u8 = 0x01;
const TAG_BUILDER_SLOT: u8 = 0x03;
const TAG_REFINE_ITERS: u8 = 0x04;
const TAG_LOG_VERBOSE: u8 = 0x05;
const TAG_WALK_CAP: u8 = 0x06;
const TAG_DD_COEFFS: u8 = 0x07;
const TAG_CL_EXTRA: u8 = 0x08;
const TAG_ROUTE3_PIN: u8 = 0x09;
const TAG_CU_ROW_BASE: u8 = 0x40;
const TAG_ANCILLARY_MIN: u8 = 0xC0;

/// What the program writes to the transaction log (tag 0x05). Log lines cost
/// compute; Minimal keeps the STATUS line, which is enough to read the outcome.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum LogLevel {
    /// The standard lines (also what no tag means).
    Default = 0,
    /// The standard lines plus per-pool and per-route diagnostics.
    Verbose = 1,
    /// The identification line and the STATUS line only.
    Minimal = 2,
    /// The identification line only.
    Off = 3,
}

/// One pool table entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RouterPool {
    pub venue: u8,
    pub flags: u8,
    pub n_dyn: u8,
    /// Mint indexes of the pool's two sides: 0 base, 1 token, 2 bridge.
    /// Order does not matter; encoded lo < hi.
    pub mint_a: u8,
    pub mint_b: u8,
}

/// A pool's role in a 3-leg shape, from its pair: D = base/token (0x10),
/// X = base/bridge (0x20), I = token/bridge (0x21).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Direct,
    Bridge,
    Intermediate,
}

impl RouterPool {
    pub fn role(&self) -> Option<Role> {
        let (lo, hi) = if self.mint_a < self.mint_b { (self.mint_a, self.mint_b) } else { (self.mint_b, self.mint_a) };
        match (lo, hi) {
            (0, 1) => Some(Role::Direct),
            (0, 2) => Some(Role::Bridge),
            (1, 2) => Some(Role::Intermediate),
            _ => None,
        }
    }
}

/// The optional extension block. Everything here has a compiled default on
/// chain; leave the field None / empty to take it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RouterExt {
    /// Allow bits over 2-hop routes "buy pool i, sell pool j" = bit i*8 + j.
    /// None = every directed pair. In a 3-leg shape only D-D pairs are legal.
    pub route_pin: Option<u64>,
    /// 3-leg shapes only: allow bits over 3-hop cycles, bit a*16 + b*4 + c
    /// (a buys from the base, b is the middle I pool, c sells back).
    pub route3_pin: Option<u64>,
    /// The slot the builder observed; informational (logged by the program).
    pub builder_slot: Option<u64>,
    /// Leave it None: the program's own value (1..=32 otherwise).
    pub refine_iters: Option<u8>,
    /// The program's log level; None = Default (no tag on the wire).
    pub log_level: Option<LogLevel>,
    /// Leave it None: no cap on the bins the program may use.
    pub walk_cap: Option<u16>,
    /// LEGACY, leave it None.
    #[deprecated(note = "legacy tuning value, do not set it: the program's own compute values are measured on a very large set of real trades, and a hand-picked one makes it trade smaller or fail. Use estimate_compute / estimate_cycle and with_reserve instead")]
    pub dd_coeffs: Option<(u16, u16)>,
    /// LEGACY, leave it None.
    #[deprecated(note = "legacy tuning value, do not set it: the program's own compute values are measured on a very large set of real trades, and a hand-picked one makes it trade smaller or fail. Use estimate_compute / estimate_cycle and with_reserve instead")]
    pub cl_extra: Option<(u16, u16)>,
    /// LEGACY, leave it empty.
    #[deprecated(note = "legacy tuning value, do not set it: the program's own compute values are measured on a very large set of real trades, and a hand-picked one makes it trade smaller or fail. Use estimate_compute / estimate_cycle and with_reserve instead")]
    pub cu_rows: Vec<(u8, [u16; 4])>,
    /// A label of 1..=7 printable ASCII bytes (0x21..=0x7E, no space) the
    /// program prints in its STATUS line, to tell your senders apart in the
    /// logs. Rides ancillary tag 0xC1 and counts against its 16 bytes.
    pub memo: Option<String>,
    /// (tag >= 0xC0, payload) the program skips; 16 bytes in total at most,
    /// the memo included. Tag 0xC1 is the memo: use `memo` for it.
    pub ancillary: Vec<(u8, Vec<u8>)>,
}

impl RouterExt {
    fn is_empty(&self) -> bool {
        *self == RouterExt::default()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RouterHeader {
    pub no_fail: bool,
    pub flash_loan: bool,
    pub fixed_size: bool,
    pub extra_mints: u8,
    pub three_legs: bool,
    pub base: u8,
    pub cu_budget: u32,
    pub min_profit: u64,
    pub amount_ceiling: u64,
    pub cu_tail: u16,
    pub pools: Vec<RouterPool>,
    pub ext: RouterExt,
}

fn bad(msg: impl Into<String>) -> SdkError {
    SdkError::Wire(msg.into())
}

/// Every route a header can fire, as the program enumerates them: (valid
/// 2-hop bits, valid 3-hop bits).
fn valid_routes(pools: &[RouterPool], three_legs: bool) -> (u64, u64) {
    let n = pools.len();
    let role = |k: usize| pools[k].role();
    let mut two = 0u64;
    for i in 0..n {
        for j in 0..n {
            if i == j {
                continue;
            }
            if three_legs && (role(i) != Some(Role::Direct) || role(j) != Some(Role::Direct)) {
                continue;
            }
            two |= 1u64 << (i * 8 + j);
        }
    }
    let mut three = 0u64;
    if three_legs {
        for a in 0..n {
            for b in 0..n {
                for c in 0..n {
                    if a == b || b == c || a == c || role(b) != Some(Role::Intermediate) {
                        continue;
                    }
                    let fwd = role(a) == Some(Role::Direct) && role(c) == Some(Role::Bridge);
                    let rev = role(a) == Some(Role::Bridge) && role(c) == Some(Role::Direct);
                    if fwd || rev {
                        three |= 1u64 << (a * 16 + b * 4 + c);
                    }
                }
            }
        }
    }
    (two, three)
}

/// The route set a header leaves allowed: no pin tag = everything; a present
/// pin tag names its class's complete set and the other class is empty unless
/// its own tag is present too.
fn route_sets(h: &RouterHeader) -> (u64, u64) {
    let (two, three) = valid_routes(&h.pools, h.three_legs);
    match (h.ext.route_pin, h.ext.route3_pin) {
        (None, None) => (two, three),
        (p2, p3) => (p2.unwrap_or(0) & two, p3.unwrap_or(0) & three),
    }
}

/// A knob in units of 100 CU: 0 (compiled) or CU_KNOB_UNITS_MIN..=MAX.
fn knob_units(v: u16, what: &str, code: u32) -> Result<()> {
    if v != 0 && !(CU_KNOB_UNITS_MIN..=CU_KNOB_UNITS_MAX).contains(&v) {
        return Err(bad(format!("{what} {v}: 0 or {CU_KNOB_UNITS_MIN}..={CU_KNOB_UNITS_MAX} (error {code} on chain)")));
    }
    Ok(())
}

/// A per-step knob in raw CU: 0 (compiled) or at least CU_KNOB_PER_STEP_MIN.
fn knob_step(v: u16, what: &str, code: u32) -> Result<()> {
    if v != 0 && v < CU_KNOB_PER_STEP_MIN {
        return Err(bad(format!("{what} {v}: 0 or at least {CU_KNOB_PER_STEP_MIN} (error {code} on chain)")));
    }
    Ok(())
}

fn push_tag(out: &mut Vec<u8>, tag: u8, payload: &[u8]) {
    out.push(tag);
    out.push(payload.len() as u8);
    out.extend_from_slice(payload);
}

/// Encode the instruction data (opcode included).
#[allow(deprecated)]
pub fn encode(h: &RouterHeader) -> Result<Vec<u8>> {
    let n = h.pools.len();
    if !(2..=4).contains(&n) {
        return Err(bad(format!("{n} pools, the engine takes 2..=4")));
    }
    if h.extra_mints > 1 {
        return Err(bad(format!("{} extra mints: the program takes 0 or 1", h.extra_mints)));
    }
    if (h.extra_mints == 1) != h.three_legs {
        return Err(bad(format!(
            "extra mints {} with three_legs {}: a bridge mint requires 3 legs and 3 legs require a bridge mint",
            h.extra_mints, h.three_legs
        )));
    }
    if h.base > 1 {
        return Err(bad(format!("base {} (0 wSOL, 1 USDC)", h.base)));
    }
    if h.cu_budget == 0 || (h.cu_budget as u64) > CU_BUDGET_MAX {
        return Err(bad(format!("cu_budget {}: 1..={CU_BUDGET_MAX} (error 43 on chain)", h.cu_budget)));
    }
    if h.cu_tail != 0 && !(CU_KNOB_UNITS_MIN..=CU_KNOB_UNITS_MAX).contains(&h.cu_tail) {
        return Err(bad(format!("cu_tail {}: 0 or {CU_KNOB_UNITS_MIN}..={CU_KNOB_UNITS_MAX} (error 44 on chain)", h.cu_tail)));
    }
    if h.amount_ceiling == 0 {
        return Err(bad("amount_ceiling 0"));
    }
    let n_mints = 2 + h.extra_mints;
    for (k, p) in h.pools.iter().enumerate() {
        if !venue_known(p.venue) {
            return Err(bad(format!("pool {k}: unknown venue {}", p.venue)));
        }
        if !venue_routed(p.venue) {
            return Err(SdkError::VenueOff { index: k, venue: p.venue });
        }
        if p.n_dyn > 8 {
            return Err(bad(format!("pool {k}: n_dyn {} > 8", p.n_dyn)));
        }
        if p.flags & !flags_allowed(p.venue) != 0 {
            return Err(bad(format!(
                "pool {k}: flags {:#04x} carry a bit venue {} does not define (allowed {:#04x})",
                p.flags, p.venue, flags_allowed(p.venue)
            )));
        }
        if p.n_dyn != 0 && !has_dyn(p.venue) {
            return Err(bad(format!("pool {k}: n_dyn {} on venue {}, which has no dynamic accounts", p.n_dyn, p.venue)));
        }
        if p.mint_a == p.mint_b || p.mint_a >= n_mints || p.mint_b >= n_mints {
            return Err(bad(format!("pool {k}: mints {}/{} with {n_mints} mints", p.mint_a, p.mint_b)));
        }
        let role = p.role().ok_or_else(|| bad(format!("pool {k}: mints {}/{} name no role", p.mint_a, p.mint_b)))?;
        if p.flags & FLAG_CONSTANT != 0 && role != Role::Bridge {
            return Err(bad(format!("pool {k}: CONSTANT (b7) on a {role:?} pool; only the bridge (X) pool")));
        }
        // Pump OWN_QUOTE (b4) iff the pool is quoted in the bridge mint (an
        // I pool): the program's rule, a 130 on chain otherwise.
        if p.venue == 1 && (p.flags & PUMP_FLAG_OWN_QUOTE != 0) != (role == Role::Intermediate) {
            return Err(bad(format!(
                "pool {k}: Pump OWN_QUOTE (b4) {} on a {role:?} pool; the bit belongs exactly to a Pump pool quoted in the bridge mint",
                if p.flags & PUMP_FLAG_OWN_QUOTE != 0 { "set" } else { "clear" }
            )));
        }
    }
    if h.three_legs {
        let has = |r: Role| h.pools.iter().any(|p| p.role() == Some(r));
        if !(has(Role::Direct) && has(Role::Intermediate) && has(Role::Bridge)) {
            return Err(bad("3-leg shape without a complete cycle (needs a D, an I and an X pool)"));
        }
    } else if h.ext.route3_pin.is_some() {
        return Err(bad("route3 pin (tag 0x09) in a 2-leg shape"));
    }
    if h.fixed_size {
        let (two, three) = route_sets(h);
        let routes = two.count_ones() + three.count_ones();
        if routes != 1 {
            return Err(bad(format!("fixed_size with {routes} allowed routes (needs exactly one)")));
        }
    }

    let mut flags = 0u8;
    if h.no_fail {
        flags |= F_NO_FAIL;
    }
    if h.flash_loan {
        flags |= F_FLASH_LOAN;
    }
    if h.fixed_size {
        flags |= F_FIXED_SIZE;
    }
    if !h.ext.is_empty() {
        flags |= F_EXT;
    }
    let shape = (n as u8) | (h.extra_mints << 4) | (if h.three_legs { 1 << 6 } else { 0 });

    let mut out = Vec::with_capacity(ROUTER_MAX_LEN);
    out.push(ROUTER_OPCODE);
    out.push(ROUTER_VERSION);
    out.push(flags);
    out.push(shape);
    out.push(h.base);
    out.extend_from_slice(&h.cu_budget.to_le_bytes());
    out.extend_from_slice(&h.min_profit.to_le_bytes());
    out.extend_from_slice(&h.amount_ceiling.to_le_bytes());
    out.extend_from_slice(&h.cu_tail.to_le_bytes());
    debug_assert_eq!(out.len(), 1 + CORE_LEN);
    for p in &h.pools {
        let (lo, hi) = if p.mint_a < p.mint_b { (p.mint_a, p.mint_b) } else { (p.mint_b, p.mint_a) };
        out.extend_from_slice(&[p.venue, p.flags, p.n_dyn, lo | (hi << 4)]);
    }

    // Extension block: ascending tags, each once, fixed lengths.
    let e = &h.ext;
    let (valid2, valid3) = valid_routes(&h.pools, h.three_legs);
    if let Some(pin) = e.route_pin {
        if pin == 0 || pin & !valid2 != 0 {
            return Err(bad(format!("route pin {pin:#x} outside the valid pairs {valid2:#x}")));
        }
        push_tag(&mut out, TAG_ROUTE_PIN, &pin.to_le_bytes());
    }
    if let Some(s) = e.builder_slot {
        push_tag(&mut out, TAG_BUILDER_SLOT, &s.to_le_bytes());
    }
    if let Some(r) = e.refine_iters {
        if r == 0 || r > 32 {
            return Err(bad(format!("refine_iters {r}: 1..=32 (error 47 above)")));
        }
        push_tag(&mut out, TAG_REFINE_ITERS, &[r]);
    }
    if let Some(v) = e.log_level {
        push_tag(&mut out, TAG_LOG_VERBOSE, &[v as u8]);
    }
    if let Some(w) = e.walk_cap {
        push_tag(&mut out, TAG_WALK_CAP, &w.to_le_bytes());
    }
    if let Some((a, b)) = e.dd_coeffs {
        knob_units(a, "dd_coeffs fixed", 48)?;
        knob_step(b, "dd_coeffs per bin", 49)?;
        let mut p = [0u8; 4];
        p[0..2].copy_from_slice(&a.to_le_bytes());
        p[2..4].copy_from_slice(&b.to_le_bytes());
        push_tag(&mut out, TAG_DD_COEFFS, &p);
    }
    if let Some((a, b)) = e.cl_extra {
        knob_step(a, "cl_extra per group", 93)?;
        knob_step(b, "cl_extra eval per fill", 94)?;
        let mut p = [0u8; 4];
        p[0..2].copy_from_slice(&a.to_le_bytes());
        p[2..4].copy_from_slice(&b.to_le_bytes());
        push_tag(&mut out, TAG_CL_EXTRA, &p);
    }
    if let Some(pin) = e.route3_pin {
        if pin == 0 || pin & !valid3 != 0 {
            return Err(bad(format!("route3 pin {pin:#x} outside the valid 3-hop cycles {valid3:#x}")));
        }
        push_tag(&mut out, TAG_ROUTE3_PIN, &pin.to_le_bytes());
    }
    let mut rows = e.cu_rows.clone();
    rows.sort_by_key(|r| r.0);
    for w in rows.windows(2) {
        if w[0].0 == w[1].0 {
            return Err(bad(format!("two CU rows for venue {}", w[0].0)));
        }
    }
    for (venue, row) in &rows {
        let allowed: [bool; 4] = match venue {
            0 => [false, true, true, false],
            1 => [false, false, false, true],
            3 => [true, true, true, false],
            _ => return Err(bad(format!("no CU row for venue {venue} (error 132 on chain)"))),
        };
        if row.iter().zip(allowed).any(|(v, ok)| *v != 0 && !ok) {
            return Err(bad(format!("CU row for venue {venue}: a cell with no knob is nonzero")));
        }
        // The program's range per cell.
        match venue {
            0 => {
                knob_step(row[1], "DLMM walk_step", 45)?;
                knob_step(row[2], "DLMM fill_step", 97)?;
            }
            1 => knob_units(row[3], "Pump swap_base", 96)?,
            _ => {
                knob_units(row[0], "Orca select", 91)?;
                knob_step(row[1], "Orca walk_step", 92)?;
                knob_step(row[2], "Orca fill_step", 95)?;
            }
        }
        let mut p = [0u8; 8];
        for (k, v) in row.iter().enumerate() {
            p[k * 2..k * 2 + 2].copy_from_slice(&v.to_le_bytes());
        }
        push_tag(&mut out, TAG_CU_ROW_BASE + venue, &p);
    }
    let mut anc = e.ancillary.clone();
    if anc.iter().any(|a| a.0 == TAG_MEMO) {
        return Err(bad(format!("ancillary tag {TAG_MEMO:#04x} is the memo: set RouterExt::memo")));
    }
    if let Some(m) = &e.memo {
        let b = m.as_bytes();
        if b.is_empty() || b.len() > MEMO_MAX || b.iter().any(|c| !(0x21..=0x7E).contains(c)) {
            return Err(bad(format!("memo {m:?}: 1..={MEMO_MAX} printable ASCII bytes, no space (error 130 on chain)")));
        }
        anc.push((TAG_MEMO, b.to_vec()));
    }
    anc.sort_by_key(|a| a.0);
    let mut anc_total = 0usize;
    for (k, (tag, payload)) in anc.iter().enumerate() {
        if *tag < TAG_ANCILLARY_MIN {
            return Err(bad(format!("ancillary tag {tag:#04x} below 0xC0")));
        }
        if k > 0 && anc[k - 1].0 == *tag {
            return Err(bad(format!("ancillary tag {tag:#04x} repeated")));
        }
        anc_total += 2 + payload.len();
        push_tag(&mut out, *tag, payload);
    }
    if anc_total > ANCILLARY_MAX {
        return Err(bad(format!("ancillary block {anc_total} B > {ANCILLARY_MAX} B")));
    }
    if out.len() > ROUTER_MAX_LEN {
        return Err(bad(format!("header {} B > {ROUTER_MAX_LEN} B", out.len())));
    }
    Ok(out)
}

/// Total accounts the program derives for these pools and extra mints.
pub fn derived_account_count(pools: &[RouterPool], extra_mints: u8) -> Option<usize> {
    let p: Vec<(u8, u8, u8)> = pools.iter().map(|p| (p.venue, p.flags, p.n_dyn)).collect();
    plan_v2(0, true, 1 + extra_mints as usize, &p, None).ok().map(|plan| plan.total)
}

/// Is this instruction data a router wire of core version 4?
pub fn is_router(data: &[u8]) -> bool {
    data.len() >= 1 + CORE_LEN && data.len() <= ROUTER_MAX_LEN && data[0] == ROUTER_OPCODE && data[1] == ROUTER_VERSION
}
