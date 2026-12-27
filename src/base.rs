//! The two bases the deployed program trades in. Every route starts and ends
//! in the base; the profit guard, the fee and the vault are in it.

use solana_pubkey::Pubkey;

use crate::constants::*;
use crate::pda;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Base {
    /// Header base byte 0.
    WSol,
    /// Header base byte 1: the compiled second base of the mainnet build.
    Usdc,
}

impl Base {
    pub fn byte(self) -> u8 {
        match self {
            Base::WSol => 0,
            Base::Usdc => 1,
        }
    }

    pub fn mint(self) -> Pubkey {
        match self {
            Base::WSol => WSOL_MINT,
            Base::Usdc => USDC_MINT,
        }
    }

    pub fn from_mint(mint: &Pubkey) -> Option<Base> {
        if *mint == WSOL_MINT {
            Some(Base::WSol)
        } else if *mint == USDC_MINT {
            Some(Base::Usdc)
        } else {
            None
        }
    }

    /// The compiled fee accounts a self-funded fire in this base may pay into.
    pub fn fee_accounts(self) -> &'static [Pubkey; 5] {
        match self {
            Base::WSol => &FEE_ACCOUNTS_WSOL,
            Base::Usdc => &FEE_ACCOUNTS_USDC,
        }
    }

    /// The vault state account of this base (header slot 4).
    pub fn vault_state(self) -> Pubkey {
        match self {
            Base::WSol => VAULT_STATE_WSOL,
            Base::Usdc => VAULT_STATE_USDC,
        }
    }

    /// The vault's token account of this base (header slot 5).
    pub fn vault_ata(self) -> Pubkey {
        pda::associated_token_address(&self.vault_state(), &self.mint(), &SPL_TOKEN)
    }

    /// The payer's classic-SPL ATA of this base: the profit guard (header
    /// slot 2) and, with Kamino, the flash borrow destination.
    pub fn payer_ata(self, payer: &Pubkey) -> Pubkey {
        pda::associated_token_address(payer, &self.mint(), &SPL_TOKEN)
    }
}
