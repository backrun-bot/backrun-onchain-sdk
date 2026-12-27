//! Where the trade money comes from, and what that does to the header.
//!
//! Layout v2 lays the same 11 header slots in every mode. The mode decides
//! three things: whether the core's flash flag is set, whether the vault ATA
//! (slot 5) is writable, and which compiled fee account sits in slot 3.
//!
//!   SelfFunded   FLASH_OFF. The payer trades their own base. The program
//!                charges the protocol fee from the payer's base ATA into the
//!                fee account at slot 3 (its own SPL transfer).
//!   Vault        FLASH_ON. The program's vault lends the shortfall between
//!                the sized trade and what the payer holds, inside the
//!                instruction, and takes principal + fee back in the repay.
//!                Slot 3 is still laid (a compiled fee account) but unused.
//!   KaminoFlash  FLASH_OFF for the program; a Kamino borrow / repay pair
//!                wraps the instruction at the transaction level and the
//!                payer's base ATA is pre-credited. The protocol fee is the
//!                self-funded one.

use solana_pubkey::Pubkey;

use crate::base::Base;
use crate::error::{Result, SdkError};
use crate::kamino::KaminoFlashCtx;
use crate::layout::HeaderAccounts;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CapitalMode {
    /// Own funds. `fee_account` picks one of the compiled fee accounts of the
    /// base; None takes the first of the list.
    SelfFunded { fee_account: Option<Pubkey> },
    /// The program's own vault lends. Slot 3 still holds a compiled fee
    /// account (the program pins it as a token account); `fee_account` names
    /// which, None takes the first of the list.
    Vault { fee_account: Option<Pubkey> },
    /// A Kamino flash loan of `amount` base units around a self-funded fire.
    KaminoFlash { ctx: KaminoFlashCtx, amount: u64, fee_account: Option<Pubkey> },
}

impl CapitalMode {
    pub fn self_funded() -> Self {
        CapitalMode::SelfFunded { fee_account: None }
    }
    /// Self-funded, paying into a named compiled fee account (spreads write
    /// locks across the five when many fires land in one slot).
    pub fn self_funded_paying(fee_account: Pubkey) -> Self {
        CapitalMode::SelfFunded { fee_account: Some(fee_account) }
    }
    pub fn vault() -> Self {
        CapitalMode::Vault { fee_account: None }
    }
    /// Vault lending, with a named compiled fee account in the (unused) slot 3.
    pub fn vault_paying(fee_account: Pubkey) -> Self {
        CapitalMode::Vault { fee_account: Some(fee_account) }
    }
    pub fn kamino(ctx: KaminoFlashCtx, amount: u64) -> Self {
        CapitalMode::KaminoFlash { ctx, amount, fee_account: None }
    }

    /// The core / multi flash flag.
    pub fn flash_on(&self) -> bool {
        matches!(self, CapitalMode::Vault { .. })
    }

    /// The Kamino wrap, when this mode has one.
    pub fn kamino_flash(&self) -> Option<(&KaminoFlashCtx, u64)> {
        match self {
            CapitalMode::KaminoFlash { ctx, amount, .. } => Some((ctx, *amount)),
            _ => None,
        }
    }

    /// Header slot 3 for this base: the named compiled fee account, or the
    /// first of the list. A name outside the list is refused here because the
    /// program refuses it on chain (error 99) after the legs have run.
    pub fn fee_account_for(&self, base: Base) -> Result<Pubkey> {
        let named = match self {
            CapitalMode::SelfFunded { fee_account } => *fee_account,
            CapitalMode::KaminoFlash { fee_account, .. } => *fee_account,
            CapitalMode::Vault { fee_account } => *fee_account,
        };
        let list = base.fee_accounts();
        match named {
            None => Ok(list[0]),
            Some(k) if list.contains(&k) => Ok(k),
            Some(k) => Err(SdkError::FeeAccountNotListed(k)),
        }
    }

    /// The 11-slot header for `payer` in `base` under this mode.
    pub fn header_accounts(&self, payer: &Pubkey, base: Base) -> Result<HeaderAccounts> {
        Ok(HeaderAccounts {
            payer: *payer,
            base_mint: base.mint(),
            base_ata: base.payer_ata(payer),
            fee_account: self.fee_account_for(base)?,
            vault_state: base.vault_state(),
            vault_ata: base.vault_ata(),
            flash: self.flash_on(),
        })
    }
}
