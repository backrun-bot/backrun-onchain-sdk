//! Kamino KLend flash borrow / repay around a self-funded fire.
//!
//! KLend forbids CPI on both flash instructions, so they are TOP-LEVEL
//! siblings of the program instruction, never inner calls:
//!
//!   [ComputeBudget ...]
//!   flash_borrow_reserve_liquidity(x)            pre-credits the payer's base ATA
//!   backrun-onchain router / MULTI (FLASH_OFF)  spends it, self-funded as far
//!                                                as the program is concerned
//!   flash_repay_reserve_liquidity(x, borrow_ix_index)  pulls x + fee back
//!
//! The program needs nothing for this: the borrow lands before the fire (the
//! principal is just part of the guard's pre snapshot) and the repay lands
//! after it. The one economic tie-in is that the repay fee is paid AFTER the
//! guard window, so the builder folds fee_lamports(x) into the header's
//! min_profit.
//!
//! The account order is a port of klend-interface instructions/flash.rs; the
//! on-chain matcher re-validates both lists and the amounts, so any drift
//! fails at simulate.

use solana_instruction::{AccountMeta, Instruction};
use solana_pubkey::Pubkey;

use crate::base::Base;
use crate::constants::*;
use crate::error::{Result, SdkError};

// Reserve account byte offsets (klend Reserve, repr(C)): disc(8) +
// version(8) + last_update(16) => lending_market @ 32; liquidity @ 128 =
// mint(32) + supply_vault(32) + fee_vault(32); flash fee at 4904.
const OFF_LENDING_MARKET: usize = 32;
const OFF_LIQUIDITY_MINT: usize = 128;
const OFF_SUPPLY_VAULT: usize = 160;
const OFF_FEE_VAULT: usize = 192;
const OFF_FLASH_LOAN_FEE_SF: usize = 4904;
const RESERVE_MIN_LEN: usize = OFF_FLASH_LOAN_FEE_SF + 8;
/// flash_loan_fee_sf == u64::MAX means flash loans are disabled on the reserve.
const FLASH_DISABLED_SF: u64 = u64::MAX;
/// Lending-market authority PDA seed; a data-less PDA checked by seeds.
const SEED_LMA: &[u8] = b"lma";

/// The Main Market reserve that lends a base.
pub fn reserve_for_base(base: Base) -> Pubkey {
    match base {
        Base::WSol => KLEND_SOL_RESERVE,
        Base::Usdc => KLEND_USDC_RESERVE,
    }
}

/// Everything the two flash instructions need, resolved once from the
/// reserve account's bytes (fetched by the caller; this module does no RPC).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KaminoFlashCtx {
    pub lending_market: Pubkey,
    pub market_authority: Pubkey,
    pub reserve: Pubkey,
    pub liquidity_mint: Pubkey,
    pub supply_vault: Pubkey,
    pub fee_vault: Pubkey,
    /// Fixed-point U68F60 flash fee (fraction = fee_sf / 2^60).
    pub fee_sf: u64,
}

impl KaminoFlashCtx {
    /// Build from the reserve's raw account data. Refuses a short account and
    /// a reserve with flash loans disabled. The vaults are READ FROM STATE,
    /// not derived: the PDA derivation does not match the Main Market vaults.
    pub fn from_reserve_bytes(reserve: Pubkey, data: &[u8]) -> Result<Self> {
        if data.len() < RESERVE_MIN_LEN {
            return Err(SdkError::Kamino(format!("reserve too short: {} < {RESERVE_MIN_LEN} (wrong account?)", data.len())));
        }
        let key = |off: usize| -> Pubkey {
            let mut b = [0u8; 32];
            b.copy_from_slice(&data[off..off + 32]);
            Pubkey::new_from_array(b)
        };
        let fee_sf = u64::from_le_bytes(data[OFF_FLASH_LOAN_FEE_SF..OFF_FLASH_LOAN_FEE_SF + 8].try_into().expect("8 bytes"));
        if fee_sf == FLASH_DISABLED_SF {
            return Err(SdkError::Kamino("flash loans disabled on this reserve (fee_sf = u64::MAX)".into()));
        }
        let lending_market = key(OFF_LENDING_MARKET);
        let market_authority = Pubkey::find_program_address(&[SEED_LMA, lending_market.as_ref()], &KLEND_PROGRAM).0;
        Ok(Self {
            lending_market,
            market_authority,
            reserve,
            liquidity_mint: key(OFF_LIQUIDITY_MINT),
            supply_vault: key(OFF_SUPPLY_VAULT),
            fee_vault: key(OFF_FEE_VAULT),
            fee_sf,
        })
    }

    /// Flash fee for a borrow of `amount`: amount * fee_sf / 2^60, rounded UP,
    /// floored at 1. KLend computes the fee on the repay; the builder adds
    /// this to min_profit so the guard covers it, and ceiling is the only
    /// rounding that cannot under-cover whichever way KLend rounds.
    pub fn fee_lamports(&self, amount: u64) -> u64 {
        let f = (amount as u128) * (self.fee_sf as u128);
        let fee = ((f + ((1u128 << 60) - 1)) >> 60) as u64;
        fee.max(1)
    }

    /// The fee rate in hundredths of a basis point.
    pub fn fee_bps_x100(&self) -> u64 {
        (((self.fee_sf as u128) * 1_000_000u128) >> 60) as u64
    }
}

/// One flash instruction: a borrow when `repay_of` is None, a repay carrying
/// the borrow's top-level index otherwise. The two account lists are
/// positionally identical (user destination == user source == the payer's
/// base ATA), which the KLend matcher requires.
fn flash_ix(ctx: &KaminoFlashCtx, payer: Pubkey, base_ata: Pubkey, amount: u64, repay_of: Option<u8>) -> Instruction {
    let accounts = vec![
        AccountMeta::new_readonly(payer, true),
        AccountMeta::new_readonly(ctx.market_authority, false),
        AccountMeta::new_readonly(ctx.lending_market, false),
        AccountMeta::new(ctx.reserve, false),
        AccountMeta::new_readonly(ctx.liquidity_mint, false),
        AccountMeta::new(ctx.supply_vault, false),
        AccountMeta::new(base_ata, false),
        AccountMeta::new(ctx.fee_vault, false),
        // referrer_token_state and referrer_account = None: the KLend program
        // id is Anchor's None placeholder here (KLend's own convention).
        AccountMeta::new_readonly(KLEND_PROGRAM, false),
        AccountMeta::new_readonly(KLEND_PROGRAM, false),
        AccountMeta::new_readonly(INSTRUCTIONS_SYSVAR, false),
        AccountMeta::new_readonly(SPL_TOKEN, false),
    ];
    let mut data = Vec::with_capacity(17);
    match repay_of {
        None => {
            data.extend_from_slice(&KLEND_FLASH_BORROW_DISC);
            data.extend_from_slice(&amount.to_le_bytes());
        }
        Some(i) => {
            data.extend_from_slice(&KLEND_FLASH_REPAY_DISC);
            data.extend_from_slice(&amount.to_le_bytes());
            data.push(i);
        }
    }
    Instruction { program_id: KLEND_PROGRAM, accounts, data }
}

pub fn flash_borrow_ix(ctx: &KaminoFlashCtx, payer: Pubkey, base_ata: Pubkey, amount: u64) -> Instruction {
    flash_ix(ctx, payer, base_ata, amount, None)
}

/// `borrow_instruction_index` MUST be the borrow's actual top-level position,
/// counting the ComputeBudget instructions before it.
pub fn flash_repay_ix(ctx: &KaminoFlashCtx, payer: Pubkey, base_ata: Pubkey, amount: u64, borrow_instruction_index: u8) -> Instruction {
    flash_ix(ctx, payer, base_ata, amount, Some(borrow_instruction_index))
}

/// Check that every KLend flash repay in a FINAL instruction list points at
/// its borrow: same index, same amount, identical accounts. KLend's matcher
/// does exactly this on chain and reverts the whole transaction otherwise, so
/// inserting an instruction in front after building (a nonce advance) is a
/// paid revert; run this on the list that is about to be compiled.
pub fn verify_flash_indices(ixs: &[Instruction]) -> Result<()> {
    let bad = |s: String| SdkError::Kamino(s);
    let mut borrows = 0usize;
    let mut repays = 0usize;
    for (i, ix) in ixs.iter().enumerate() {
        if ix.program_id != KLEND_PROGRAM || ix.data.len() < 16 {
            continue;
        }
        if ix.data[..8] == KLEND_FLASH_BORROW_DISC {
            borrows += 1;
            continue;
        }
        if ix.data[..8] != KLEND_FLASH_REPAY_DISC {
            continue;
        }
        repays += 1;
        if ix.data.len() < 17 {
            return Err(bad(format!("flash repay at index {i} has no borrow_instruction_index byte")));
        }
        let bi = ix.data[16] as usize;
        let Some(b) = ixs.get(bi) else {
            return Err(bad(format!("flash repay at index {i} points at borrow index {bi}, past the end ({} ixs)", ixs.len())));
        };
        if b.program_id != KLEND_PROGRAM || b.data.len() < 16 || b.data[..8] != KLEND_FLASH_BORROW_DISC {
            return Err(bad(format!("flash repay at index {i} points at index {bi}, which is not a flash borrow")));
        }
        if b.data[8..16] != ix.data[8..16] {
            return Err(bad(format!("flash repay at index {i} and borrow at {bi} carry different amounts")));
        }
        if b.accounts.len() != ix.accounts.len() || b.accounts.iter().zip(ix.accounts.iter()).any(|(x, y)| x.pubkey != y.pubkey) {
            return Err(bad(format!("flash repay at index {i} and borrow at {bi} have different account lists")));
        }
        if bi >= i {
            return Err(bad(format!("flash repay at index {i} points at a borrow ({bi}) that does not precede it")));
        }
    }
    if borrows != repays {
        return Err(bad(format!("{borrows} flash borrow(s) but {repays} repay(s)")));
    }
    Ok(())
}
