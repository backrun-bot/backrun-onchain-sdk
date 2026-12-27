//! Typed build errors. Every one of these is a shape the program would refuse
//! on chain, caught before a signature is spent.

use solana_pubkey::Pubkey;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum SdkError {
    #[error("pool count {0}: a router instruction takes 2..=4 pools (3..=4 when bridged)")]
    PoolCount(usize),

    #[error("pool {index}: venue {venue} has no layout group")]
    UnknownVenue { index: usize, venue: u8 },

    #[error("pool {index}: venue {venue} is not routed by the deployed program build (error 133)")]
    VenueOff { index: usize, venue: u8 },

    #[error("pool {index}: {what}")]
    Pool { index: usize, what: String },

    #[error("pool {index} ({pool}) is listed twice; the program refuses a repeated pool (error 142)")]
    DuplicatePool { index: usize, pool: Pubkey },

    #[error("pool {index} ({pool}): side {mint} is neither the base, the token nor the bridge mint")]
    SideNotInMints { index: usize, pool: Pubkey, mint: Pubkey },

    #[error("pool {index} ({pool}): both sides map to mint index {idx}")]
    SameSide { index: usize, pool: Pubkey, idx: u8 },

    #[error("pool {index}: pair {lo}/{hi} names no role (D = base/token, X = base/bridge, I = token/bridge)")]
    NoRole { index: usize, lo: u8, hi: u8 },

    #[error("pool {index}: CONSTANT is allowed on a bridge (X) pool only")]
    ConstantNotOnBridge { index: usize },

    #[error("pool {index}: {n} dynamic accounts, the wire allows at most 8")]
    TooManyDyn { index: usize, n: usize },

    #[error("pool {index}: {n} dynamic accounts, the venue needs at least 1")]
    NoDyn { index: usize, n: usize },

    #[error("no token mint: a 2-leg menu needs a mint beside the base on every pool")]
    NoTokenMint,

    #[error("the token mint equals the base mint")]
    TokenIsBase,

    #[error("the bridge mint {0} equals the token or the base")]
    BridgeNotDistinct(Pubkey),

    #[error("a 3-leg shape needs one pool of every role (D, I and X); got D {d}, I {i}, X {x}")]
    IncompleteCycle { d: usize, i: usize, x: usize },

    #[error("mint {0} is owned by {1}, which is neither Token nor Token-2022")]
    MintProgram(Pubkey, Pubkey),

    #[error("Pump pools are in the menu but no PumpGlobals were given (protocol and buyback fee recipients)")]
    MissingPumpGlobals,

    #[error("Pump pool {pool}: trade_v2 on a cashback coin; PumpSwap V2 refuses cashback coins")]
    PumpV2Cashback { pool: Pubkey },

    #[error(
        "pool {index} ({pool}): OWN_QUOTE (b4) is {} but the pool's quote is {} the bridge mint; \
         the program requires the bit exactly on a Pump pool quoted in the bridge mint (error 130)",
        if *set { "set" } else { "clear" },
        if *bridge_quoted { "" } else { "not" }
    )]
    PumpOwnQuote { index: usize, pool: Pubkey, set: bool, bridge_quoted: bool },

    #[error("fee account {0} is not one of the compiled fee accounts of this base (program error 99)")]
    FeeAccountNotListed(Pubkey),

    #[error("compute unit limit {0} leaves no budget for the program")]
    NoSizerBudget(u32),

    #[error("compute reserve {0} is under the minimum of 5,000; 15,000 is the default (README, The reserve)")]
    ReserveTooSmall(u32),

    #[error("compute limit {0} (program budget plus reserve) is over the 1,400,000 transaction ceiling")]
    ComputeOverCeiling(u64),

    #[error("compute estimate: {0}")]
    Estimate(String),

    #[error("amount ceiling is 0")]
    ZeroCeiling,

    #[error("router wire: {0}")]
    Wire(String),

    #[error("layout: {0}")]
    Layout(String),

    #[error("account audit: {0}")]
    Audit(String),

    #[error("{what} references {n} distinct accounts, over the {max} per-transaction lock ceiling")]
    TooManyAccounts { what: &'static str, n: usize, max: usize },

    #[error("multi: {0}")]
    Multi(String),

    #[error("kamino: {0}")]
    Kamino(String),
}

pub type Result<T> = std::result::Result<T, SdkError>;
