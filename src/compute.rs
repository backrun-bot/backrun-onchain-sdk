//! The compute budget the program is told about.
//!
//! The program cannot ask the runtime how much CU it has left (that syscall
//! is not active on mainnet), so the header carries it: cu_budget. The
//! builder passes `unit_limit` as is; the transaction's SetComputeUnitLimit is
//! `unit_limit + reserve`. The reserve is automatic (15,000): room for a swap
//! that costs more than the program expected. Raise it for other instructions.
//! `Menu::estimate_compute` gives a `unit_limit` from your quotes.

use solana_instruction::{AccountMeta, Instruction};

use crate::constants::{COMPUTE_BUDGET_PROGRAM, CU_TX_CEILING};
use crate::error::{Result, SdkError};

/// The reserve every transaction gets unless `with_reserve` says otherwise.
/// Right for a fire with nothing else in the transaction.
pub const DEFAULT_CU_RESERVE: u32 = 15_000;
/// The smallest reserve `build()` accepts.
pub const MIN_CU_RESERVE: u32 = 5_000;
/// What a Kamino wrap (borrow and repay) spends outside the program: add it to
/// the reserve under `CapitalMode::kamino`.
pub const KAMINO_FLASH_CU: u32 = 73_000;

/// The header's cu_budget for a `unit_limit`: the number itself.
/// A builder refuses 0 (the program rejects a 0 budget).
pub fn ix_entry_budget(cu_limit: u32) -> u32 {
    cu_limit
}

/// The CU plan of a MULTI transaction: (the SetComputeUnitLimit to write, the
/// per-set cu_budget). Each set gets `per_set`; the limit is n_sets x per_set.
pub fn multi_cu_plan(per_set: u32, n_sets: usize) -> Result<(u32, u32)> {
    if !(2..=4).contains(&n_sets) {
        return Err(SdkError::Multi(format!("{n_sets} sets, need 2..=4")));
    }
    if per_set == 0 {
        return Err(SdkError::NoSizerBudget(per_set));
    }
    let limit = (n_sets as u32).saturating_mul(per_set);
    if limit > CU_TX_CEILING {
        return Err(SdkError::Multi(format!(
            "{n_sets} sets at {per_set} CU each need a {limit} CU limit, over the {CU_TX_CEILING} ceiling"
        )));
    }
    Ok((limit, per_set))
}

/// What the builder writes as the transaction's ComputeBudget instructions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ComputeBudget {
    /// What the program is told it may spend (the header's cu_budget).
    pub unit_limit: u32,
    /// Added to `unit_limit` for the transaction's SetComputeUnitLimit; the
    /// program is not told about it. `DEFAULT_CU_RESERVE` unless set, never
    /// under `MIN_CU_RESERVE`.
    pub reserve: u32,
    /// SetComputeUnitPrice in micro-lamports per CU; None writes no price.
    pub unit_price_micro_lamports: Option<u64>,
}

impl ComputeBudget {
    /// What the program is told. The transaction's limit is this plus the
    /// automatic reserve of 15,000 (README, The reserve).
    pub fn new(unit_limit: u32) -> Self {
        ComputeBudget { unit_limit, reserve: DEFAULT_CU_RESERVE, unit_price_micro_lamports: None }
    }
    /// Another reserve than the automatic one: compute the transaction has
    /// beyond the program's budget. This SETS the number, it does not add to
    /// 15,000. 15,000 is what we recommend, 10,000 is also good; keep it above
    /// 5,000 (`MIN_CU_RESERVE`), under that `build()` refuses. Unused compute
    /// is not spent, but the priority fee is charged on the whole limit.
    pub fn with_reserve(mut self, units: u32) -> Self {
        self.reserve = units;
        self
    }
    /// The transaction's SetComputeUnitLimit: `unit_limit + reserve`. Refuses
    /// a reserve under the minimum and a total over the ceiling.
    pub fn tx_limit(&self) -> Result<u32> {
        if self.reserve < MIN_CU_RESERVE {
            return Err(SdkError::ReserveTooSmall(self.reserve));
        }
        match self.unit_limit.checked_add(self.reserve) {
            Some(l) if l <= CU_TX_CEILING => Ok(l),
            _ => Err(SdkError::ComputeOverCeiling(self.unit_limit as u64 + self.reserve as u64)),
        }
    }
    pub fn with_price(mut self, micro_lamports: u64) -> Self {
        self.unit_price_micro_lamports = Some(micro_lamports);
        self
    }
    /// The instructions, limit first, in the order the builders lay them.
    pub fn instructions(&self) -> Vec<Instruction> {
        let mut v = vec![set_compute_unit_limit_ix(self.unit_limit.saturating_add(self.reserve))];
        if let Some(p) = self.unit_price_micro_lamports {
            v.push(set_compute_unit_price_ix(p));
        }
        v
    }
}

/// ComputeBudgetInstruction::SetComputeUnitLimit (tag 2, u32 LE).
pub fn set_compute_unit_limit_ix(units: u32) -> Instruction {
    let mut data = vec![2u8];
    data.extend_from_slice(&units.to_le_bytes());
    Instruction { program_id: COMPUTE_BUDGET_PROGRAM, accounts: Vec::<AccountMeta>::new(), data }
}

/// ComputeBudgetInstruction::SetComputeUnitPrice (tag 3, u64 LE).
pub fn set_compute_unit_price_ix(micro_lamports: u64) -> Instruction {
    let mut data = vec![3u8];
    data.extend_from_slice(&micro_lamports.to_le_bytes());
    Instruction { program_id: COMPUTE_BUDGET_PROGRAM, accounts: Vec::<AccountMeta>::new(), data }
}
