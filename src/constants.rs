//! Every address and wire constant the deployed program pins.
//!
//! The program compares the accounts it receives against these, so a wrong
//! value here is a clean reject on chain (error 139 / 143).

use solana_pubkey::Pubkey;

// ---------------------------------------------------------------------------
// The program
// ---------------------------------------------------------------------------

/// The deployed program.
pub const PROGRAM_ID: Pubkey = Pubkey::from_str_const("BackRN8iAAGeHRz8U6vUnXSbENa9YoMgtsNaNjrsNeAX");

/// The program build the compute table (estimate.rs) was measured on. Information
/// only: later builds take the same transactions.
#[deprecated(since = "0.4.1", note = "the SDK is not tied to a program build; only ROUTER_VERSION has to match")]
pub const TARGET_PROGRAM_VERSION: &str = "v203";

/// Account layout version carried by the MULTI core (byte 1 of the core).
/// The router instruction carries it implicitly through its core version.
pub const LAYOUT_VERSION: u8 = 2;

/// The router instruction: a one-byte opcode tested before the 8-byte
/// discriminator split.
pub const ROUTER_OPCODE: u8 = 0xA2;
/// Router core version 4 = layout v2 with the 11-slot header. Version 3 (the
/// older 12-slot header) is refused with error 130.
pub const ROUTER_VERSION: u8 = 4;
/// Whole router instruction data, opcode included, may not exceed this.
pub const ROUTER_MAX_LEN: usize = 96;

/// Ancillary tag of the memo, and its length bound.
pub const TAG_MEMO: u8 = 0xC1;
pub const MEMO_MAX: usize = 7;

/// Upper bound of the header's cu_budget (error 43 above it, and at 0).
pub const CU_BUDGET_MAX: u64 = 1_400_000;
/// Knobs in units of 100 CU (all legacy): 0 = the program's own value, else within this range.
pub const CU_KNOB_UNITS_MIN: u16 = 100;
pub const CU_KNOB_UNITS_MAX: u16 = 14_000;
/// Per-step knobs (all legacy): 0 = the program's own value, else at least this.
pub const CU_KNOB_PER_STEP_MIN: u16 = 500;

/// MULTI: sha256("global:arb_execute_multi")[..8].
pub const MULTI_DISCRIMINATOR: [u8; 8] = [0xa1, 0x2a, 0xb8, 0x18, 0x6e, 0xf4, 0x28, 0x88];
/// MULTI core version 2 = layout v2.
pub const MULTI_VERSION: u8 = 2;

// ---------------------------------------------------------------------------
// System accounts in the fixed header
// ---------------------------------------------------------------------------

pub const SPL_TOKEN: Pubkey = Pubkey::from_str_const("TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA");
pub const SPL_TOKEN_2022: Pubkey = Pubkey::from_str_const("TokenzQdBNbLqP5VEhdkAS6EPFLC1PHnBqCXEpPxuEb");
pub const SYSTEM_PROGRAM: Pubkey = Pubkey::from_str_const("11111111111111111111111111111111");
pub const ATA_PROGRAM: Pubkey = Pubkey::from_str_const("ATokenGPvbdGVxr1b2hvZbsiqW5xWH25efTNsLJA8knL");
pub const MEMO_PROGRAM: Pubkey = Pubkey::from_str_const("MemoSq4gqABAXKb96qnH8TysNcWxMyWCqXgDLGmfcHr");
pub const INSTRUCTIONS_SYSVAR: Pubkey = Pubkey::from_str_const("Sysvar1nstructions1111111111111111111111111");
pub const COMPUTE_BUDGET_PROGRAM: Pubkey = Pubkey::from_str_const("ComputeBudget111111111111111111111111111111");

// ---------------------------------------------------------------------------
// Bases
// ---------------------------------------------------------------------------

pub const WSOL_MINT: Pubkey = Pubkey::from_str_const("So11111111111111111111111111111111111111112");
/// The compiled second base (base byte 1) of the mainnet build.
pub const USDC_MINT: Pubkey = Pubkey::from_str_const("EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v");

// ---------------------------------------------------------------------------
// Fee terms
// ---------------------------------------------------------------------------

/// Protocol fee in basis points of REALIZED profit (10%).
pub const FEE_BPS: u16 = 1000;

/// The five compiled wSOL fee accounts. A self-funded fire in wSOL must name
/// one of them in header slot 3 or the program refuses it (error 99). Each is
/// an SPL Token account owned by the wSOL vault PDA.
pub const FEE_ACCOUNTS_WSOL: [Pubkey; 5] = [
    Pubkey::from_str_const("feeAHJoX9cX7nET2XfFTRTQ3k7eLqerfNP7f9RrvGCK"),
    Pubkey::from_str_const("feeBMu7b5RnLuXTdhLjjKdDNWWCd9UxSGT6j7iHGL6v"),
    Pubkey::from_str_const("feeCfWFZJsqVWp2euqEU2hntLyCr1TcD3eWfwtUix3Y"),
    Pubkey::from_str_const("feeDcRJbiBhxVVrMacnC1ryMQpaCQEQfGL5ao6ptvbG"),
    Pubkey::from_str_const("feeEwX8pKZHdy9QRVVQhq8b9BNvRWCTDaEoZwGUHXKV"),
];

/// The five compiled USDC fee accounts (base byte 1).
pub const FEE_ACCOUNTS_USDC: [Pubkey; 5] = [
    Pubkey::from_str_const("feeFoXoPS6u8s1DDSw93vTJ197ZMdS7JYmHRSBNqbfs"),
    Pubkey::from_str_const("feeGVi18ZbhVbc1hVgNmAqdSxBTA8x3XAKpRNBrRev5"),
    Pubkey::from_str_const("feeHZxwYypeEKMvSEowczvy8fkiGK8d4zA58UHWeJtQ"),
    Pubkey::from_str_const("feeRXesHrdCrtZn5woTmZfe63NzEPvpigz7cHPb9s8i"),
    Pubkey::from_str_const("feeXYZkd1BuwVMj5aNdRu6N9HEfx2aupitHgaNuNEra"),
];

// ---------------------------------------------------------------------------
// The flash-lending vault (one per base)
// ---------------------------------------------------------------------------

/// The wSOL vault state account.
pub const VAULT_STATE_WSOL: Pubkey = Pubkey::from_str_const("vSoLvC4UKu5HPNam12AeHx76AGusip6zc8QJbfUwJfC");
/// The USDC vault state account.
pub const VAULT_STATE_USDC: Pubkey = Pubkey::from_str_const("vUSDvz9ojSRrqT2RfLDryMgAibPHxWA5BmHcx7aFJ1W");

// ---------------------------------------------------------------------------
// Venues: program ids and the singletons the venue blocks carry
// ---------------------------------------------------------------------------

pub const METEORA_DLMM: Pubkey = Pubkey::from_str_const("LBUZKhRxPF3XUpBCjp4YzTKgLccjZhTSDM9YuVaPwxo");
pub const METEORA_DLMM_EVENT_AUTHORITY: Pubkey = Pubkey::from_str_const("D1ZN9Wj1fRSUQfCjhvnu1hqDMT7hzjzBBpi12nVniYD6");

pub const PUMP_AMM: Pubkey = Pubkey::from_str_const("pAMMBay6oceH9fJKBRHGP5D4bD4sWpmSwMn52FMfXEA");
/// Pump's bonding curve program (never called; `pda::pump_is_third_party`).
pub const PUMP_BONDING_CURVE: Pubkey = Pubkey::from_str_const("6EF8rrecthR5Dkzon8Nwu78hRvfCKubJ14M5uBEwF6P");
pub const PUMP_GLOBAL_CONFIG: Pubkey = Pubkey::from_str_const("ADyA8hdefvWN2dbGGWFotbzWxrAvLW83WG6QCVXvJKqw");
pub const PUMP_EVENT_AUTHORITY: Pubkey = Pubkey::from_str_const("GS4CU59F31iL7aR2Q8zVS8DRrcRnXX1yjQ66TqNVQnaR");
pub const PUMP_FEE_PROGRAM: Pubkey = Pubkey::from_str_const("pfeeUxB6jkeY1Hxd7CsFCAjcbHA9rWtchMGdZ6VojVZ");
pub const PUMP_FEE_CONFIG: Pubkey = Pubkey::from_str_const("5PHirr8joyTMp9JMm6nW7hNDVyEYdkzDqazxPD7RaTjx");
pub const PUMP_GLOBAL_VOLUME_ACCUMULATOR: Pubkey = Pubkey::from_str_const("C2aFPdENg4A2HQsmrd5rTw5TaYBX5Ku887cWjbFKtZpw");
/// Pump AMM PDA seeds the per-payer and per-pool accounts derive from.
pub const PUMP_USER_VOLUME_ACCUMULATOR_SEED: &[u8] = b"user_volume_accumulator";
pub const PUMP_CREATOR_VAULT_SEED: &[u8] = b"creator_vault";
pub const PUMP_POOL_V2_SEED: &[u8] = b"pool-v2";

pub const METEORA_DAMM_V2: Pubkey = Pubkey::from_str_const("cpamdpZCGKUy5JxQXB4dcpGPiikHawvSWAd6mEn1sGG");
pub const METEORA_DAMM_V2_POOL_AUTHORITY: Pubkey = Pubkey::from_str_const("HLnpSz9h2S4hiLQ43rnSD9XkcUThA7B8hQMKmDaiTLcC");
pub const METEORA_DAMM_V2_EVENT_AUTHORITY: Pubkey = Pubkey::from_str_const("3rmHSu74h1ZcmAisVcWerTCiRDQbUrBKmcwptYGjHfet");

pub const ORCA_WHIRLPOOL: Pubkey = Pubkey::from_str_const("whirLbMiicVdio4qvUfM5KAg6Ct8VwpYzGff3uctyCc");

pub const RAYDIUM_AMM_V4: Pubkey = Pubkey::from_str_const("675kPX9MHTjS2zt1qfr1NYHuzeLXfQM9H24wFSUt1Mp8");
pub const RAYDIUM_AMM_V4_AUTHORITY: Pubkey = Pubkey::from_str_const("5Q544fKrFoe6tsEbD7S8EmxGTJYAKtTVhAW5Q5pge4j1");

pub const TESSERA_V: Pubkey = Pubkey::from_str_const("TessVdML9pBGgG9yGks7o4HewRaXVAMuoVj4x83GLQH");

pub const RAYDIUM_CPMM: Pubkey = Pubkey::from_str_const("CPMMoo8L3F4NbTegBCKVNunggL7H1ZpdTHKxQB5qKP1C");
pub const RAYDIUM_CPMM_AUTHORITY: Pubkey = Pubkey::from_str_const("GpMZbSM2GgvTKHJirzeGfMFoaZ8UR2X7F4v8vHTvxFbL");

pub const RAYDIUM_CLMM: Pubkey = Pubkey::from_str_const("CAMMCzo5YL8w4VFF8KVHrK22GGUsp5VTaW7grrKgrWqK");

// Tessera V (venue 5) above: the layout defines it, but the deployed build
// does not route it (error 133); build() refuses it.

// Meteora DLMM Pro (venue 8). Routed by the deployed build. The event
// authority is the PDA of seed "__event_authority" under the program; a test
// below derives it again.
pub const METEORA_DLMM_PRO: Pubkey = Pubkey::from_str_const("dPro1D5wiqnGMH8vMDG23jh35btTHoWdyqXjqkqxe8n");
pub const METEORA_DLMM_PRO_POOL_AUTHORITY: Pubkey = Pubkey::from_str_const("FSUXyUKbTJ4A5Ccz5M6Uo4J2myc3RsDKTPU9vZwyeXru");
pub const METEORA_DLMM_PRO_EVENT_AUTHORITY: Pubkey = Pubkey::from_str_const("6D8NF9HL6eTrheURXz9fLvrL1L7Uzfy5JAA2bCAUEN13");
/// DLMM Pro PDA seeds (under METEORA_DLMM_PRO): ["oracle", pool],
/// ["bitmap", pool], ["tick_array", pool, index as i32 LE].
pub const DLMM_PRO_ORACLE_SEED: &[u8] = b"oracle";
pub const DLMM_PRO_BITMAP_SEED: &[u8] = b"bitmap";
pub const DLMM_PRO_TICK_ARRAY_SEED: &[u8] = b"tick_array";
/// Ticks per DLMM Pro tick array; the array index of a tick is
/// floor(floor(tick / tick_spacing) / 128).
pub const DLMM_PRO_TICKS_PER_ARRAY: i32 = 128;

// ---------------------------------------------------------------------------
// Kamino KLend (an OPTIONAL capital source, outside the program)
// ---------------------------------------------------------------------------

pub const KLEND_PROGRAM: Pubkey = Pubkey::from_str_const("KLend2g3cP87fffoy8q1mQqGKjrxjC8boSyAYavgmjD");
/// Kamino Main Market wSOL reserve.
pub const KLEND_SOL_RESERVE: Pubkey = Pubkey::from_str_const("d4A2prbA2whesmvHaL88BH6Ewn5N4bTSU2Ze8P6Bc4Q");
/// Kamino Main Market USDC reserve.
pub const KLEND_USDC_RESERVE: Pubkey = Pubkey::from_str_const("D6q6wuQSrifJKZYpR1M8R4YawnLDtDsMmWM1NbBmgJ59");
/// sha256("global:flash_borrow_reserve_liquidity")[..8].
pub const KLEND_FLASH_BORROW_DISC: [u8; 8] = [0x87, 0xe7, 0x34, 0xa7, 0x07, 0x34, 0xd4, 0xc1];
/// sha256("global:flash_repay_reserve_liquidity")[..8].
pub const KLEND_FLASH_REPAY_DISC: [u8; 8] = [0xb9, 0x75, 0x00, 0xcb, 0x60, 0xf5, 0xb4, 0xba];

// ---------------------------------------------------------------------------
// Transaction-level limits the builders check before the program would
// ---------------------------------------------------------------------------

/// Solana per-transaction compute ceiling.
pub const CU_TX_CEILING: u32 = 1_400_000;
/// Per-transaction distinct-account lock ceiling for v0 / legacy messages.
pub const MAX_TX_ACCOUNT_LOCKS: usize = 64;

#[cfg(test)]
mod dlmm_pro_ids {
    use super::*;

    // The pinned DLMM Pro event authority is the PDA the program derives.
    #[test]
    fn event_authority_is_the_pda() {
        let (pda, _) = Pubkey::find_program_address(&[b"__event_authority"], &METEORA_DLMM_PRO);
        assert_eq!(pda, METEORA_DLMM_PRO_EVENT_AUTHORITY);
    }
}
