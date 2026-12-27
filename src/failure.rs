//! What went wrong with a transaction, and what a bot should do about it.
//!
//! `read_failure` takes the transaction's log lines and says whose error it
//! was; `Failure::action` what to do. With the number alone, `program_code`.
//!
//! The same number means different things in different programs, so prefer the
//! logs: a DEX's error comes out of the transaction as a bare number too.

use core::str::FromStr;

use solana_pubkey::Pubkey;

use crate::constants::PROGRAM_ID;

/// What the bot should do.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Action {
    /// No arbitrage left. The normal case; only the fee was paid.
    Forget,
    /// Drop this quote; stop using the pool if it repeats.
    DropPool,
    /// The pool or token misbehaved. Never use it again.
    BanPool,
    /// One of the payer's token accounts is missing or wrong.
    FixSetup,
    /// The vault holds less than the size asked for.
    SmallerCeiling,
    /// Out of compute: raise the reserve, then the limit.
    MoreCompute,
    /// Vault lending is off for now.
    UseOwnFunds,
    /// A bug in the build, or an SDK older than the program. Do not retry.
    FixBuild,
    /// Another instruction of the transaction failed, not this program.
    NotOurs,
    /// Should not happen: stop and look at it.
    Alert,
}

/// One error code of the program.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProgramCode {
    pub code: u32,
    pub name: &'static str,
    pub action: Action,
    pub meaning: &'static str,
}

const fn c(code: u32, name: &'static str, action: Action, meaning: &'static str) -> ProgramCode {
    ProgramCode { code, name, action, meaning }
}

/// Every code a caller can meet, in order. The README's table is the same.
pub const PROGRAM_CODES: &[ProgramCode] = &[
    c(0, "InvalidArgs", Action::FixSetup, "malformed arguments; also when the payer's base token account does not exist"),
    c(3, "Unauthorized", Action::FixBuild, "header slot 0 is not a writable signer"),
    c(40, "NonZeroPadding", Action::FixBuild, "a reserved byte is set"),
    c(42, "InvalidEnumValue", Action::FixBuild, "an enum byte out of range"),
    c(43, "OutOfRangeNumeric", Action::FixBuild, "cu_budget is 0 or above 1,400,000"),
    c(44, "CuTailOutOfRange", Action::FixBuild, "cu_tail nonzero but outside 100..=14,000"),
    c(45, "LegacyKnobOutOfRange", Action::FixBuild, "a legacy compute knob is set and out of its range"),
    c(46, "LegacyKnobOutOfRange", Action::FixBuild, "a legacy compute knob is set and out of its range"),
    c(47, "RefineItersOutOfRange", Action::FixBuild, "refine_iters above 32"),
    c(48, "LegacyKnobOutOfRange", Action::FixBuild, "a legacy compute knob is set and out of its range"),
    c(49, "LegacyKnobOutOfRange", Action::FixBuild, "a legacy compute knob is set and out of its range"),
    c(50, "ProfitBelowThreshold", Action::Forget, "the swaps ran and the gain was below fee + min_profit: reverted"),
    c(55, "SearchFoundNoArb", Action::Forget, "no route cleared the floor at sizing; nothing was traded (no_fail clear)"),
    c(56, "WrongTokenProgramOwner", Action::FixSetup, "a profit-critical token account is not owned by the Token program"),
    c(57, "ProfitAccountDrained", Action::Forget, "the base ATA ended below where it started"),
    c(59, "AtaAuthorityGranted", Action::BanPool, "after the swaps one of the payer's ATAs carries a delegate or close authority"),
    c(82, "PoolStateTooShort", Action::FixBuild, "a pool account is shorter than the fields read"),
    c(83, "PoolOwnerMismatch", Action::FixBuild, "a pool account is not owned by its venue program"),
    c(84, "PumpEffectiveQuoteInvalid", Action::DropPool, "Pump pool effective quote reserves out of range"),
    c(91, "LegacyKnobOutOfRange", Action::FixBuild, "a legacy compute knob is set and out of its range"),
    c(92, "LegacyKnobOutOfRange", Action::FixBuild, "a legacy compute knob is set and out of its range"),
    c(93, "LegacyKnobOutOfRange", Action::FixBuild, "a legacy compute knob is set and out of its range"),
    c(94, "LegacyKnobOutOfRange", Action::FixBuild, "a legacy compute knob is set and out of its range"),
    c(95, "LegacyKnobOutOfRange", Action::FixBuild, "a legacy compute knob is set and out of its range"),
    c(96, "LegacyKnobOutOfRange", Action::FixBuild, "a legacy compute knob is set and out of its range"),
    c(97, "LegacyKnobOutOfRange", Action::FixBuild, "a legacy compute knob is set and out of its range"),
    c(99, "FeeRecipientMismatch", Action::FixBuild, "self-funded: header slot 3 is not one of the compiled fee accounts of the base"),
    c(101, "VaultPaused", Action::UseOwnFunds, "vault lending halted"),
    c(105, "BorrowExceedsCap", Action::SmallerCeiling, "the shortfall exceeds the vault's balance"),
    c(113, "FireBaseNotPayers", Action::FixSetup, "the base (profit) token account is not a token account owned by the payer; checked before any loan or swap"),
    c(115, "FireAccountOwnerChanged", Action::BanPool, "after the swaps, the base, token or bridge token account is no longer owned by the payer (checked before the fee and the repay)"),
    c(116, "FirePayerChanged", Action::BanPool, "after the swaps, the payer wallet was assigned to another program or given data"),
    c(120, "WsolMintNotNative", Action::FixBuild, "the guard account is not a wSOL account"),
    c(122, "LayoutVersionMismatch", Action::FixBuild, "MULTI core layout byte is not 2"),
    c(123, "FlashModeUnsupported", Action::FixBuild, "flash flag neither 0 nor 1"),
    c(124, "IntermediateAtaDrained", Action::BanPool, "the token ATA ended below its starting balance"),
    c(125, "NativeSolDrained", Action::BanPool, "the payer's lamports fell by more than rent across the swaps"),
    c(126, "BaseNotAllowed", Action::FixBuild, "base byte above 1"),
    c(127, "VaultBaseMismatch", Action::FixBuild, "the vault at slot 4 lends another base than the guard holds"),
    c(128, "BaseMintMismatch", Action::FixBuild, "the guard / fee account's mint is not the base (USDC base)"),
    c(130, "RouterMalformed", Action::FixBuild, "the router wire: version, reserved bit, counts, lengths, tag order, a flag bit the venue does not define, a log level above 3, a bad memo, the derived account total differs from the list, a pin outside the routes"),
    c(131, "RouterPhaseLimit", Action::FixBuild, "a well-formed header asking for more than the program supports (2 or 3 extra mints, more than 4 pools)"),
    c(132, "RouterUnsupportedTag", Action::FixBuild, "an extension tag the program does not carry, or a CU row for a venue without knobs"),
    c(133, "RouterVenueOff", Action::FixBuild, "a venue the deployed build does not route (Tessera V)"),
    c(134, "RouterBridgeDrained", Action::BanPool, "the bridge ATA ended below its starting balance"),
    c(135, "RouterBridgeAccounts", Action::FixBuild, "the bridge mint block fails its checks"),
    c(136, "MultiMalformed", Action::FixBuild, "the MULTI wire: version, reserved bits, set count, record lengths, account total, a set with no_fail / flash set, another base or min_profit 0, budgets over 1,400,000"),
    c(137, "MultiSetLimit", Action::FixBuild, "more than 4 sets"),
    c(139, "LayoutHeaderPin", Action::FixBuild, "a header slot 1..10 is not the account the layout names, or slot 3 is not a token account"),
    c(140, "LayoutWritability", Action::FixBuild, "an account's writability differs from the layout (slot 5 follows the flash flag)"),
    c(142, "LayoutDuplicatePool", Action::FixBuild, "the same pool twice"),
    c(143, "LayoutVenuePin", Action::FixBuild, "a venue block account or a group marker is not the expected address"),
    c(144, "LayoutMintBlock", Action::FixSetup, "a mint block fails its checks: mint owner, ATA owner / mint / authority, a delegate or close authority, a repeated mint"),
];

/// One of OUR program's codes. None = a number the program does not return to
/// a caller: treat it as `Action::Alert`.
pub fn program_code(code: u32) -> Option<&'static ProgramCode> {
    PROGRAM_CODES.iter().find(|c| c.code == code)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reason {
    /// A custom error number of `Failure::program`.
    Code(u32),
    OutOfCompute,
    /// Anything else, as the log says it.
    Other(String),
}

/// The first failure in a transaction's logs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failure {
    /// The program the error belongs to: ours, a DEX, a token program.
    pub program: Pubkey,
    pub reason: Reason,
    /// It happened in our instruction (in a swap it made, or in itself).
    pub in_our_instruction: bool,
}

impl Failure {
    pub fn action(&self) -> Action {
        match &self.reason {
            Reason::OutOfCompute => Action::MoreCompute,
            _ if !self.in_our_instruction => Action::NotOurs,
            Reason::Code(n) if self.program == PROGRAM_ID => program_code(*n).map_or(Action::Alert, |c| c.action),
            _ if self.program == PROGRAM_ID => Action::Alert,
            _ => Action::DropPool,
        }
    }

    /// Our program's code, when it is one.
    pub fn program_code(&self) -> Option<&'static ProgramCode> {
        match self.reason {
            Reason::Code(n) if self.program == PROGRAM_ID => program_code(n),
            _ => None,
        }
    }
}

/// Whose error a failed transaction's logs show. None = no program failed in
/// them: it landed, never ran (blockhash, fee, account locks), or the node cut
/// the log.
pub fn read_failure<S: AsRef<str>>(logs: &[S]) -> Option<Failure> {
    let mut first: Option<(Pubkey, &str)> = None;
    let mut ours = false;
    for line in logs {
        // "Program log: .." lines are free text: "log:" is not an address.
        let Some((id, why)) = line.as_ref().strip_prefix("Program ").and_then(|l| l.split_once(" failed: ")) else { continue };
        let Ok(id) = Pubkey::from_str(id) else { continue };
        ours |= id == PROGRAM_ID;
        first.get_or_insert((id, why));
    }
    let (program, why) = first?;
    let reason = if let Some(n) = why.strip_prefix("custom program error: 0x").and_then(|h| u32::from_str_radix(h.trim(), 16).ok()) {
        Reason::Code(n)
    } else if why.contains("exceeded CUs meter") || why.contains("Computational budget exceeded") {
        Reason::OutOfCompute
    } else {
        Reason::Other(why.to_string())
    };
    Some(Failure { program, reason, in_our_instruction: ours })
}
