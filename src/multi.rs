//! MULTI (core version 2): 2..=4 independent router sets in one instruction.
//!
//! Each set is one router wire (its token, an optional bridge mint, 2..=4
//! pools, its own floor / ceiling / budget / extension block). The 11-slot
//! header is laid ONCE, then the UNION of the sets' venue blocks (venue-id
//! order; Pump's V1 extras when any set has a V1 Pump pool), then per set its
//! mint blocks and its pool groups.
//!
//! Data: [disc 8][version 2][layout 2][flags][n_sets][base][0 0 0] then per
//! set [set_len u8][n_acc u8][the set's router wire], where n_acc is that
//! set's mint blocks + groups.
//!
//! Every set is decided on its own: two profitable sets both fire; a set
//! with no arb skips; a set that fires and loses reverts the whole
//! instruction. None fired: the instruction-level no_fail decides (clean Ok
//! or SearchFoundNoArb 55).

use solana_instruction::{AccountMeta, Instruction};
use solana_pubkey::Pubkey;

use crate::base::Base;
use crate::capital::CapitalMode;
use crate::compute::{multi_cu_plan, ComputeBudget, DEFAULT_CU_RESERVE};
use crate::constants::*;
use crate::error::{Result, SdkError};
use crate::kamino;
use crate::layout::{plan_v2, venue_block_len, Plan, HEADER_LEN, VENUE_TABLE};
use crate::router::{lay_router, BuiltFire, Menu};
use crate::wire::{self, CORE_LEN};

pub const MULTI_CORE_LEN: usize = 8;
pub const MULTI_MIN_SETS: usize = 2;
pub const MULTI_MAX_SETS: usize = 4;
pub const RECORD_HDR_LEN: usize = 2;
/// The multi core's flags byte in the instruction data (disc 8 + 2).
pub const MULTI_FLAGS_BYTE: usize = 8 + 2;
const F_NO_FAIL: u8 = 1 << 0;
const F_FLASH_LOAN: u8 = 1 << 1;
// Router core offsets inside a set's data (after the opcode byte).
const CORE_FLAGS: usize = 2;
const CORE_SHAPE: usize = 3;
const CORE_BASE: usize = 4;
const CORE_CU_BUDGET: usize = 5;
const CORE_MIN_PROFIT: usize = 9;
const CORE_POOLS: usize = 27;

fn bad(msg: impl Into<String>) -> SdkError {
    SdkError::Multi(msg.into())
}

fn u64_at(d: &[u8], o: usize) -> u64 {
    u64::from_le_bytes(d[o..o + 8].try_into().expect("8 bytes"))
}
fn u32_at(d: &[u8], o: usize) -> u32 {
    u32::from_le_bytes(d[o..o + 4].try_into().expect("4 bytes"))
}

/// The shape of a finished router set: (non-base mints, pool table as
/// (venue, flags, n_dyn)), read off its data.
fn set_shape(d: &[u8]) -> Result<(usize, Vec<(u8, u8, u8)>)> {
    let shape = d[CORE_SHAPE];
    let n_pools = (shape & 0x0F) as usize;
    let e_mints = 1 + ((shape >> 4) & 0x03) as usize;
    let mut pools = Vec::with_capacity(n_pools);
    for k in 0..n_pools {
        let desc = d.get(CORE_POOLS + 4 * k..CORE_POOLS + 4 * (k + 1)).ok_or_else(|| bad(format!("pool table truncated at pool {k}")))?;
        pools.push((desc[0], desc[1], desc[2]));
    }
    Ok((e_mints, pools))
}

/// The accounts a lone set's venue blocks take (dropped per set; the union is
/// laid once).
fn venue_block_total(plan: &Plan) -> usize {
    (0..VENUE_TABLE as u8).filter(|v| plan.venue_block[*v as usize].is_some()).map(|v| venue_block_len(v, plan.pump_v1_extras).unwrap_or(0)).sum()
}

/// Total accounts the wire derives: the header, the union venue blocks, then
/// every set's slots.
pub fn derived_account_count(venue_blocks: usize, n_acc: &[usize]) -> usize {
    HEADER_LEN + venue_blocks + n_acc.iter().sum::<usize>()
}

/// Lay N finished router set instructions as ONE multi instruction. Every
/// set must be a router instruction of this program with no_fail and
/// flash_loan clear in ITS core, base = `base`, min_profit >= 1, and the same
/// 11-slot header as set 0. The multi flags carry `no_fail` and `flash`.
pub fn assemble_multi(base: Base, no_fail: bool, flash: bool, sets: &[Instruction]) -> Result<Instruction> {
    let n = sets.len();
    if !(MULTI_MIN_SETS..=MULTI_MAX_SETS).contains(&n) {
        return Err(bad(format!("{n} sets, need {MULTI_MIN_SETS}..={MULTI_MAX_SETS}")));
    }
    let mut cu_sum: u32 = 0;
    let mut plans: Vec<Plan> = Vec::with_capacity(n);
    let mut pump_v1_any = false;
    for (k, s) in sets.iter().enumerate() {
        if s.program_id != PROGRAM_ID {
            return Err(bad(format!("set {k}: program {} is not the backrun-onchain program", s.program_id)));
        }
        let d = &s.data;
        if !wire::is_router(d) {
            return Err(bad(format!("set {k}: not a router (core version {ROUTER_VERSION}) instruction ({} B)", d.len())));
        }
        if d[CORE_FLAGS] & (wire::F_NO_FAIL | wire::F_FLASH_LOAN) != 0 {
            return Err(bad(format!(
                "set {k}: its router flags carry no_fail / flash_loan ({:#04x}); the multi flags govern",
                d[CORE_FLAGS]
            )));
        }
        if d[CORE_BASE] != base.byte() {
            return Err(bad(format!("set {k}: base {} != the instruction's base {}", d[CORE_BASE], base.byte())));
        }
        if u64_at(d, CORE_MIN_PROFIT) == 0 {
            return Err(bad(format!("set {k}: min_profit 0; a set's floor must be >= 1 (the fire detector)")));
        }
        cu_sum = cu_sum.saturating_add(u32_at(d, CORE_CU_BUDGET));
        let (e_mints, pools) = set_shape(d)?;
        let plan = plan_v2(0, true, e_mints, &pools, None).map_err(|e| bad(format!("set {k}: {e}")))?;
        if plan.total != s.accounts.len() {
            return Err(bad(format!("set {k}: {} accounts, its pool table derives {}", s.accounts.len(), plan.total)));
        }
        pump_v1_any |= plan.pump_v1_extras;
        for slot in 0..HEADER_LEN {
            let (a, b) = (&sets[0].accounts[slot], &s.accounts[slot]);
            if a.pubkey != b.pubkey || a.is_writable != b.is_writable || a.is_signer != b.is_signer {
                return Err(bad(format!(
                    "set {k}: header slot {slot} is {} (w {} s {}), set 0 has {} (w {} s {}); one header per instruction",
                    b.pubkey, b.is_writable, b.is_signer, a.pubkey, a.is_writable, a.is_signer
                )));
            }
        }
        for m in 0..e_mints {
            let ata = &s.accounts[plan.mint_blocks + 2 * m + 1];
            if !ata.is_writable {
                return Err(bad(format!("set {k}: its mint-{} ATA {} is readonly", m + 1, ata.pubkey)));
            }
        }
        plans.push(plan);
    }
    if cu_sum > CU_TX_CEILING {
        return Err(bad(format!("the sets' cu_budget add up to {cu_sum}, over the {CU_TX_CEILING} ceiling")));
    }

    // The UNION venue blocks, venue-id order: each venue's block from the
    // first set whose block has the length the union needs (Pump: the one
    // with the V1 extras when any set has a V1 Pump pool).
    let mut venue_metas: Vec<AccountMeta> = Vec::new();
    for v in 0..VENUE_TABLE as u8 {
        let want = match venue_block_len(v, pump_v1_any) {
            Some(l) => l,
            None => continue,
        };
        let mut found: Option<&[AccountMeta]> = None;
        for (s, plan) in sets.iter().zip(&plans) {
            if let Some(at) = plan.venue_block[v as usize] {
                let own = venue_block_len(v, plan.pump_v1_extras).unwrap_or(0);
                if own == want {
                    found = Some(&s.accounts[at..at + own]);
                    break;
                }
            }
        }
        let in_menu = plans.iter().any(|p| p.venue_block[v as usize].is_some());
        match (in_menu, found) {
            (false, _) => {}
            (true, Some(b)) => venue_metas.extend(b.iter().cloned()),
            (true, None) => return Err(bad(format!("venue {v}: no set lays its block in the union's form (Pump V1 extras {pump_v1_any})"))),
        }
    }

    let mut n_accs: Vec<usize> = Vec::with_capacity(n);
    let mut metas: Vec<AccountMeta> = Vec::new();
    metas.extend(sets[0].accounts[..HEADER_LEN].iter().cloned());
    metas.extend(venue_metas.iter().cloned());
    for (s, plan) in sets.iter().zip(&plans) {
        let first_group = plan.group_start[0];
        let mints_end = first_group - venue_block_total(plan);
        metas.extend(s.accounts[plan.mint_blocks..mints_end].iter().cloned());
        metas.extend(s.accounts[first_group..plan.total].iter().cloned());
        let n_acc = (mints_end - plan.mint_blocks) + (plan.total - first_group);
        if n_acc > u8::MAX as usize {
            return Err(bad(format!("a set with {n_acc} slots, over u8")));
        }
        n_accs.push(n_acc);
    }
    let derived = derived_account_count(venue_metas.len(), &n_accs);
    if metas.len() != derived || metas.len() > u8::MAX as usize {
        return Err(bad(format!("{} accounts laid, the wire derives {derived}", metas.len())));
    }

    let mut flags = 0u8;
    if no_fail {
        flags |= F_NO_FAIL;
    }
    if flash {
        flags |= F_FLASH_LOAN;
    }
    let mut data: Vec<u8> = Vec::with_capacity(8 + MULTI_CORE_LEN + n * (RECORD_HDR_LEN + ROUTER_MAX_LEN));
    data.extend_from_slice(&MULTI_DISCRIMINATOR);
    data.extend_from_slice(&[MULTI_VERSION, LAYOUT_VERSION, flags, n as u8, base.byte(), 0, 0, 0]);
    debug_assert_eq!(data.len(), 8 + MULTI_CORE_LEN);
    for (s, n_acc) in sets.iter().zip(&n_accs) {
        data.push(s.data.len() as u8);
        data.push(*n_acc as u8);
        data.extend_from_slice(&s.data);
    }
    let _ = CORE_LEN;
    Ok(Instruction { program_id: PROGRAM_ID, accounts: metas, data })
}

/// Is this a MULTI instruction (by discriminator)?
pub fn is_multi(ix: &Instruction) -> bool {
    ix.data.len() >= 8 && ix.data[..8] == MULTI_DISCRIMINATOR
}

/// Builds one MULTI instruction from 2..=4 menus, one per token.
#[derive(Debug, Clone)]
pub struct MultiBuilder {
    payer: Pubkey,
    base: Base,
    sets: Vec<Menu>,
    capital: CapitalMode,
    /// The cu_budget each set gets; the transaction limit is n_sets x this
    /// (compute::multi_cu_plan) plus the reserve.
    per_set_compute_units: Option<u32>,
    compute_reserve: u32,
    compute_unit_price: Option<u64>,
    no_fail: bool,
}

impl MultiBuilder {
    pub fn new(payer: Pubkey, base: Base) -> Self {
        MultiBuilder {
            payer,
            base,
            sets: Vec::new(),
            capital: CapitalMode::self_funded(),
            per_set_compute_units: None,
            compute_reserve: DEFAULT_CU_RESERVE,
            compute_unit_price: None,
            no_fail: false,
        }
    }
    /// One set per token. Two sets of the same token are refused: set 1 would
    /// be priced on set 0's fill.
    pub fn set(mut self, menu: Menu) -> Self {
        self.sets.push(menu);
        self
    }
    pub fn capital(mut self, capital: CapitalMode) -> Self {
        self.capital = capital;
        self
    }
    pub fn per_set_compute_units(mut self, units: u32) -> Self {
        self.per_set_compute_units = Some(units);
        self
    }
    /// Another reserve than the automatic 15,000: compute of the transaction
    /// beyond the sets' budgets, once for all sets. At least 5,000.
    pub fn compute_reserve(mut self, units: u32) -> Self {
        self.compute_reserve = units;
        self
    }
    pub fn compute_unit_price(mut self, micro_lamports: u64) -> Self {
        self.compute_unit_price = Some(micro_lamports);
        self
    }
    pub fn no_fail(mut self, on: bool) -> Self {
        self.no_fail = on;
        self
    }

    pub fn build(&self) -> Result<BuiltFire> {
        let n = self.sets.len();
        if !(MULTI_MIN_SETS..=MULTI_MAX_SETS).contains(&n) {
            return Err(bad(format!("{n} sets, need {MULTI_MIN_SETS}..={MULTI_MAX_SETS}")));
        }
        let units = self.per_set_compute_units.ok_or(SdkError::NoSizerBudget(0))?;
        let kamino = self.capital.kamino_flash();
        let (limit, per_set) = multi_cu_plan(units, n)?;
        let hdr = self.capital.header_accounts(&self.payer, self.base)?;
        let kamino_fee = kamino.map(|(ctx, amount)| ctx.fee_lamports(amount)).unwrap_or(0);
        let mut set_ixs: Vec<Instruction> = Vec::with_capacity(n);
        for (k, m) in self.sets.iter().enumerate() {
            let token = m.token.ok_or(SdkError::NoTokenMint)?;
            if let Some(j) = self.sets[..k].iter().position(|o| o.token.map(|t| t.mint) == Some(token.mint)) {
                return Err(bad(format!("sets {j} and {k} are both of token {}; one set per token", token.mint)));
            }
            if m.min_profit == 0 {
                return Err(bad(format!("set {k}: min_profit 0; a set's floor must be >= 1")));
            }
            let resolved = m.resolve(&self.payer, self.base).map_err(|e| bad(format!("set {k}: {e}")))?;
            // A set's core carries neither no_fail nor flash: the multi flags
            // govern both. The Kamino fee is folded into every set's floor;
            // whichever set fires covers it.
            let ix = lay_router(m, &resolved, &hdr, self.base, per_set, m.min_profit.saturating_add(kamino_fee), false, false)
                .map_err(|e| bad(format!("set {k}: {e}")))?;
            set_ixs.push(ix);
        }
        let ix = assemble_multi(self.base, self.no_fail, self.capital.flash_on(), &set_ixs)?;
        crate::layout::check_account_locks(&ix.accounts, "multi fire")?;
        let mut compute = ComputeBudget::new(limit).with_reserve(self.compute_reserve);
        compute.tx_limit()?;
        if let Some(p) = self.compute_unit_price {
            compute = compute.with_price(p);
        }
        let mut instructions = compute.instructions();
        let program_index;
        match kamino {
            None => {
                program_index = instructions.len();
                instructions.push(ix);
            }
            Some((ctx, amount)) => {
                let borrow_index = instructions.len() as u8;
                instructions.push(kamino::flash_borrow_ix(ctx, self.payer, hdr.base_ata, amount));
                program_index = instructions.len();
                instructions.push(ix);
                instructions.push(kamino::flash_repay_ix(ctx, self.payer, hdr.base_ata, amount, borrow_index));
                kamino::verify_flash_indices(&instructions)?;
            }
        }
        Ok(BuiltFire { instructions, program_index })
    }
}
