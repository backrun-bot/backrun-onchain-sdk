//! # backrun-onchain-sdk
//!
//! Instruction builder for the backrun-onchain program
//! (`BackRN8iAAGeHRz8U6vUnXSbENa9YoMgtsNaNjrsNeAX`), program build v203,
//! account layout v2, router core version 4.
//!
//! The program takes a MENU of 2..=4 pools of one token (plus a bridge mint
//! on a 3-leg shape), ranks every route on chain, sizes the winner against
//! live pool state and fires it, guarded by the change in the payer's base
//! token account. Building its instruction means placing 30..60 accounts in
//! an order the program derives from the instruction data; one slot off and
//! the program refuses the whole list (a clean pre-execution reject, never a
//! wrong read).
//!
//! So this crate never asks for an index. You name the pools' accounts per
//! venue, the token, the capital mode and the compute limit, and get back the
//! instruction(s):
//!
//! ```ignore
//! use backrun_onchain_sdk::*;
//!
//! let fire = RouterBuilder::new(payer, Base::WSol)
//!     .token(TokenMint::token_2022(token_mint))
//!     .pool(Pool::Dlmm(DlmmPool { .. }))
//!     .pool(Pool::Pump(PumpPool { .. }))
//!     .pump_globals(PumpGlobals { protocol_fee_recipient, buyback_fee_recipient })
//!     .amount_ceiling(2_000_000_000)
//!     .min_profit(100_000)
//!     .capital(CapitalMode::self_funded())
//!     .compute(ComputeBudget::new(300_000)) // + a reserve of 15,000 by itself
//!     .build()?;
//! // fire.instructions = [SetComputeUnitLimit, <program instruction>]
//! ```
//!
//! Everything the program validates is validated in `build()` first: the
//! wire (what the program rejects as 130 / 131 / 132 / 133 and the CU range
//! codes 43..49 / 91..97), the account list
//! (lengths, writability, the no-filler / no-repeat rule, the venue program
//! pins), the lock count. See the README for the layout table, the capital
//! modes, the fee and the error codes.

pub mod base;
pub mod capital;
pub mod compute;
pub mod constants;
pub mod error;
pub mod estimate;
pub mod failure;
pub mod kamino;
pub mod layout;
pub mod multi;
pub mod pda;
pub mod router;
pub mod venues;
pub mod wire;

/// The two solana types the API uses, so a bot needs no crate of its own for them.
pub use solana_instruction::{AccountMeta, Instruction};
pub use solana_pubkey::Pubkey;

pub use base::Base;
pub use capital::CapitalMode;
pub use compute::{ComputeBudget, DEFAULT_CU_RESERVE, KAMINO_FLASH_CU, MIN_CU_RESERVE};
pub use error::{Result, SdkError};
pub use estimate::{CycleQuote, RouteQuote};
pub use failure::{program_code, read_failure, Action, Failure, ProgramCode, Reason, PROGRAM_CODES};
pub use kamino::KaminoFlashCtx;
pub use layout::VenueId;
pub use multi::MultiBuilder;
pub use router::{BuiltFire, Menu, RouterBuilder, TokenMint};
pub use venues::{
    DammV2Pool, DlmmPool, DlmmProPool, OrcaPool, Pool, PumpGlobals, PumpPool, RaydiumClmmPool, RaydiumCpmmPool, RaydiumV4Pool, TesseraPool,
};
pub use wire::{LogLevel, RouterExt};
