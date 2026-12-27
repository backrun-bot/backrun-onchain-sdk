//! Address derivations the builder does for the caller: associated token
//! accounts, Pump's per-payer and per-pool PDAs.

use solana_pubkey::Pubkey;

use crate::constants::*;

/// The associated token account of `owner` for `mint` under `token_program`.
/// The token program is part of the seeds, so a Token-2022 mint has a
/// different ATA than the same owner's classic one.
pub fn associated_token_address(owner: &Pubkey, mint: &Pubkey, token_program: &Pubkey) -> Pubkey {
    Pubkey::find_program_address(&[owner.as_ref(), token_program.as_ref(), mint.as_ref()], &ATA_PROGRAM).0
}

/// Pump AMM: the payer's user volume accumulator PDA.
pub fn pump_user_volume_accumulator(payer: &Pubkey) -> Pubkey {
    Pubkey::find_program_address(&[PUMP_USER_VOLUME_ACCUMULATOR_SEED, payer.as_ref()], &PUMP_AMM).0
}

/// Pump AMM: the coin creator's vault authority PDA.
pub fn pump_coin_creator_vault_authority(coin_creator: &Pubkey) -> Pubkey {
    Pubkey::find_program_address(&[PUMP_CREATOR_VAULT_SEED, coin_creator.as_ref()], &PUMP_AMM).0
}

/// Orca: the whirlpool's oracle. Lay it always, also when the account does
/// not exist on chain.
pub fn orca_oracle(whirlpool: &Pubkey) -> Pubkey {
    Pubkey::find_program_address(&[b"oracle", whirlpool.as_ref()], &ORCA_WHIRLPOOL).0
}

/// PumpSwap: `PumpPool::third_party` from the pool account's `creator` and
/// `base_mint`. False for a coin that migrated from Pump's bonding curve.
pub fn pump_is_third_party(creator: &Pubkey, base_mint: &Pubkey) -> bool {
    *creator != Pubkey::find_program_address(&[b"pool-authority", base_mint.as_ref()], &PUMP_BONDING_CURVE).0
}

/// Meteora DLMM Pro: the pool's oracle.
pub fn dlmm_pro_oracle(pool: &Pubkey) -> Pubkey {
    Pubkey::find_program_address(&[DLMM_PRO_ORACLE_SEED, pool.as_ref()], &METEORA_DLMM_PRO).0
}

/// Meteora DLMM Pro: the pool's tick array bitmap extension. Lay it only when
/// the pool says it has one (byte 576 of the pool account nonzero).
pub fn dlmm_pro_bitmap_extension(pool: &Pubkey) -> Pubkey {
    Pubkey::find_program_address(&[DLMM_PRO_BITMAP_SEED, pool.as_ref()], &METEORA_DLMM_PRO).0
}

/// Meteora DLMM Pro: the tick array of `index` (see DLMM_PRO_TICKS_PER_ARRAY).
pub fn dlmm_pro_tick_array(pool: &Pubkey, index: i32) -> Pubkey {
    Pubkey::find_program_address(&[DLMM_PRO_TICK_ARRAY_SEED, pool.as_ref(), &index.to_le_bytes()], &METEORA_DLMM_PRO).0
}

/// Meteora DLMM Pro: the index of the tick array holding `tick`.
pub fn dlmm_pro_tick_array_index(tick: i32, tick_spacing: u16) -> i32 {
    tick.div_euclid(i32::from(tick_spacing.max(1))).div_euclid(DLMM_PRO_TICKS_PER_ARRAY)
}

/// Pump AMM: the pool_v2 PDA of a base (token) mint.
pub fn pump_pool_v2(base_mint: &Pubkey) -> Pubkey {
    Pubkey::find_program_address(&[PUMP_POOL_V2_SEED, base_mint.as_ref()], &PUMP_AMM).0
}
