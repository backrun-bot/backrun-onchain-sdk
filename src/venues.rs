//! Pools described by named fields, one struct per venue the program's layout
//! defines (the deployed build routes all of them but Tessera). The SDK turns each into its layout-v2 group (venues.rs is the
//! only place that knows a venue's account order), so a caller never writes a
//! slot index.
//!
//! Every account here is one the pool's own state names (vaults, oracle,
//! observation, mints) or a derived array (bin / tick arrays). The SDK does no
//! RPC: the caller reads the pool state and fills the struct. What the SDK
//! derives itself is said per field.
//!
//! Writability is the program's table (backrun-onchain layout.rs v2_required /
//! v2_optional): the program refuses an account whose writability differs
//! (error 140), so nothing here is a choice.

use solana_instruction::AccountMeta;
use solana_pubkey::Pubkey;

use crate::constants::*;
use crate::error::{Result, SdkError};
use crate::layout::*;
use crate::pda;

/// Meteora DLMM (venue 0). Group: lb_pair, reserve_x, reserve_y, oracle, then
/// the bitmap extension when the pool has one, then the bin arrays.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DlmmPool {
    pub lb_pair: Pubkey,
    pub token_x_mint: Pubkey,
    pub token_y_mint: Pubkey,
    pub reserve_x: Pubkey,
    pub reserve_y: Pubkey,
    pub oracle: Pubkey,
    /// The pool's BinArrayBitmapExtension when the account exists on chain.
    /// None lays nothing: the program passes the DLMM program account to the
    /// swap CPI for the absent extension.
    pub bitmap_extension: Option<Pubkey>,
    /// 1..=8 bin arrays. The program ranks both swap directions of every
    /// pair, so lay the arrays around the active bin covering both
    /// directions (the active one and 2 on each side is a good default).
    pub bin_arrays: Vec<Pubkey>,
}

/// PumpSwap AMM (venue 1). Group: pool, pool base vault, pool quote vault,
/// then the coin creator trio when `coin_creator` is set, then -- on a pool
/// quoted in the BRIDGE mint (an I pool) -- the pool's own quote-side fee
/// accounts (PUMP_FLAG_OWN_QUOTE, set by the SDK). The quote side of the
/// pool must be the role base (the base mint on a D or X pool, the bridge
/// mint on an I pool); Pump's "base" is the token. A menu may mix Pump pools
/// quoted in the base and in the bridge mint.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PumpPool {
    pub pool: Pubkey,
    /// Pool.base_mint: the token side.
    pub base_mint: Pubkey,
    /// Pool.quote_mint: wSOL or USDC on a D / X pool, the bridge mint on an I pool.
    pub quote_mint: Pubkey,
    pub pool_base_token_account: Pubkey,
    pub pool_quote_token_account: Pubkey,
    /// Pool.coin_creator when it is not the zero address. The SDK derives the
    /// creator vault authority, its quote ATA and the pool_v2 PDA from it.
    pub coin_creator: Option<Pubkey>,
    /// Pool.is_cashback_coin. Semantic flag: the program prices the cashback
    /// fee model; nothing is laid for it.
    pub cashback_coin: bool,
    /// The pool is not canonical (Pool.creator is not the bonding curve's
    /// pool-authority PDA of base_mint). Semantic flag: the program prices
    /// the flat-fee model; nothing is laid for it.
    pub third_party: bool,
    /// Trade through PumpSwap V2 (the compact 17-account CPI). Refused on a
    /// cashback coin. Set it when the quote is wSOL or USDC
    /// on the classic Token program and the coin is not cashback.
    pub trade_v2: bool,
}

/// Meteora DAMM v2 / cp-amm (venue 2). Group: pool, vault_a, vault_b.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DammV2Pool {
    pub pool: Pubkey,
    pub token_a_mint: Pubkey,
    pub token_b_mint: Pubkey,
    pub token_a_vault: Pubkey,
    pub token_b_vault: Pubkey,
    /// Pool.collect_fee_mode (u8 at offset 484) is 2, compounding. Used by the
    /// compute estimate only; nothing is laid or sent for it.
    pub compounding: bool,
}

/// Orca Whirlpool (venue 3). Group: whirlpool, vault_a, vault_b, oracle, then
/// the tick arrays.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OrcaPool {
    pub whirlpool: Pubkey,
    pub token_mint_a: Pubkey,
    pub token_mint_b: Pubkey,
    pub token_vault_a: Pubkey,
    pub token_vault_b: Pubkey,
    /// Always laid, writable: it carries adaptive-fee state on pools that
    /// have it and is inert on static-tier pools.
    pub oracle: Pubkey,
    /// 1..=8 tick arrays centered on the current one. 5 is a good number
    /// (the union of both directions' 3-array windows).
    pub tick_arrays: Vec<Pubkey>,
}

/// Raydium AMM V4 (venue 4). Group: amm, coin_vault, pc_vault. The mints are
/// not laid (the program reads orientation off the pool's own coin_mint);
/// they are needed here only to place the pool in the menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RaydiumV4Pool {
    pub amm: Pubkey,
    pub coin_mint: Pubkey,
    pub pc_mint: Pubkey,
    pub coin_vault: Pubkey,
    pub pc_vault: Pubkey,
}

/// Tessera V (venue 5). Group: pool, authority (readonly), vault_a, vault_b.
/// NOT routed by the deployed build (v203): build() refuses a menu with it
/// (SdkError::VenueOff; the program answers 133). Kept because the layout
/// defines it and a later build may route it again.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TesseraPool {
    pub pool: Pubkey,
    pub authority: Pubkey,
    pub mint_a: Pubkey,
    pub mint_b: Pubkey,
    pub vault_a: Pubkey,
    pub vault_b: Pubkey,
}

/// Raydium CP-Swap / CPMM (venue 6). Group: pool, amm_config (readonly),
/// vault_0, vault_1, observation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RaydiumCpmmPool {
    pub pool: Pubkey,
    pub amm_config: Pubkey,
    pub token_0_mint: Pubkey,
    pub token_1_mint: Pubkey,
    pub token_0_vault: Pubkey,
    pub token_1_vault: Pubkey,
    pub observation: Pubkey,
}

/// Raydium CLMM (venue 7). Group: pool_state, amm_config (readonly),
/// vault_0, vault_1, observation, then the tick array bitmap extension when
/// the pool has one, then the tick arrays.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RaydiumClmmPool {
    pub pool_state: Pubkey,
    pub amm_config: Pubkey,
    pub token_mint_0: Pubkey,
    pub token_mint_1: Pubkey,
    pub token_vault_0: Pubkey,
    pub token_vault_1: Pubkey,
    pub observation: Pubkey,
    /// The TickArrayBitmapExtension when the account exists on chain. Laid
    /// writable, as the program's table says.
    pub tickarray_bitmap_extension: Option<Pubkey>,
    /// 1..=8 tick arrays centered on the current one (up to
    /// 5 is a good number).
    pub tick_arrays: Vec<Pubkey>,
}

/// Meteora DLMM Pro (venue 8). Group: pool, reserve_x, reserve_y, oracle,
/// then the bitmap extension when the pool has one, then the tick arrays.
/// Its venue block (program, pool authority, event authority) is filled by
/// the SDK. Routed by the deployed build. Pool account offsets: token_x_mint
/// 8, token_y_mint 40, reserve_x 72, reserve_y 104, current tick i32 at 560,
/// tick_spacing u16 at 564, extension flag at 576.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DlmmProPool {
    pub pool: Pubkey,
    pub token_x_mint: Pubkey,
    pub token_y_mint: Pubkey,
    pub reserve_x: Pubkey,
    pub reserve_y: Pubkey,
    /// The pool's oracle: pda::dlmm_pro_oracle(pool).
    pub oracle: Pubkey,
    /// pda::dlmm_pro_bitmap_extension(pool), exactly when the pool's own
    /// flag says it has one (byte 576 nonzero). Laid writable.
    pub bitmap_extension: Option<Pubkey>,
    /// 1..=8 tick arrays that exist on chain, nearest the current one first
    /// when choosing (pda::dlmm_pro_tick_array); any order on the wire, the
    /// program resolves each by its decoded array index.
    pub tick_arrays: Vec<Pubkey>,
}

/// One pool of a menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Pool {
    Dlmm(DlmmPool),
    Pump(PumpPool),
    DammV2(DammV2Pool),
    Orca(OrcaPool),
    RaydiumV4(RaydiumV4Pool),
    Tessera(TesseraPool),
    RaydiumCpmm(RaydiumCpmmPool),
    RaydiumClmm(RaydiumClmmPool),
    DlmmPro(DlmmProPool),
}

/// The Pump venue block needs two addresses read off Pump's GlobalConfig
/// account: one protocol fee recipient (any of GlobalConfig's
/// protocol_fee_recipients) and the buyback fee recipient. One pair per
/// instruction, shared by every Pump pool in it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PumpGlobals {
    pub protocol_fee_recipient: Pubkey,
    pub buyback_fee_recipient: Pubkey,
}

/// The mints of a menu by index: 0 base, 1 token, 2 bridge, with the token
/// program that owns each.
#[derive(Debug, Clone, Copy)]
pub(crate) struct MintCtx {
    pub base: Pubkey,
    pub token: Pubkey,
    pub token_program: Pubkey,
    pub bridge: Option<Pubkey>,
    pub bridge_program: Pubkey,
}

impl MintCtx {
    pub fn index_of(&self, mint: &Pubkey) -> Option<u8> {
        if *mint == self.base {
            Some(0)
        } else if *mint == self.token {
            Some(1)
        } else if Some(*mint) == self.bridge {
            Some(2)
        } else {
            None
        }
    }
    /// Every base is a classic SPL mint (the program pins the guard and the
    /// vault ATA to the classic Token program).
    pub fn program_of(&self, idx: u8) -> Pubkey {
        match idx {
            0 => SPL_TOKEN,
            1 => self.token_program,
            _ => self.bridge_program,
        }
    }
}

/// The role base of a Pump pool from its pair: the base on a D / X pool, the
/// bridge on an I pool.
pub(crate) fn pump_role_base(lo: u8, hi: u8) -> u8 {
    if lo == 0 { 0 } else { hi }
}

/// What a Pump group needs beyond the pool's own accounts: the payer (the
/// user volume accumulator PDA) and the GlobalConfig recipients, for the
/// own-quote set of a bridge-quoted pool. `globals` None with a Pump pool in
/// the menu is MissingPumpGlobals.
#[derive(Debug, Clone, Copy)]
pub(crate) struct PumpCtx {
    pub payer: Pubkey,
    pub globals: Option<PumpGlobals>,
}

fn w(k: Pubkey) -> AccountMeta {
    AccountMeta::new(k, false)
}
fn ro(k: Pubkey) -> AccountMeta {
    AccountMeta::new_readonly(k, false)
}

impl Pool {
    pub fn venue(&self) -> VenueId {
        match self {
            Pool::Dlmm(_) => VenueId::Dlmm,
            Pool::Pump(_) => VenueId::Pump,
            Pool::DammV2(_) => VenueId::DammV2,
            Pool::Orca(_) => VenueId::Orca,
            Pool::RaydiumV4(_) => VenueId::RaydiumV4,
            Pool::Tessera(_) => VenueId::Tessera,
            Pool::RaydiumCpmm(_) => VenueId::RaydiumCpmm,
            Pool::RaydiumClmm(_) => VenueId::RaydiumClmm,
            Pool::DlmmPro(_) => VenueId::DlmmPro,
        }
    }

    /// The pool account itself (the first required account of its group; the
    /// program refuses the same pool twice, error 142).
    pub fn key(&self) -> Pubkey {
        match self {
            Pool::Dlmm(p) => p.lb_pair,
            Pool::Pump(p) => p.pool,
            Pool::DammV2(p) => p.pool,
            Pool::Orca(p) => p.whirlpool,
            Pool::RaydiumV4(p) => p.amm,
            Pool::Tessera(p) => p.pool,
            Pool::RaydiumCpmm(p) => p.pool,
            Pool::RaydiumClmm(p) => p.pool_state,
            Pool::DlmmPro(p) => p.pool,
        }
    }

    /// The pool's two mints in the pool's own order (first side, second
    /// side). For Pump: (base = the token, quote).
    pub fn sides(&self) -> (Pubkey, Pubkey) {
        match self {
            Pool::Dlmm(p) => (p.token_x_mint, p.token_y_mint),
            Pool::Pump(p) => (p.base_mint, p.quote_mint),
            Pool::DammV2(p) => (p.token_a_mint, p.token_b_mint),
            Pool::Orca(p) => (p.token_mint_a, p.token_mint_b),
            Pool::RaydiumV4(p) => (p.coin_mint, p.pc_mint),
            Pool::Tessera(p) => (p.mint_a, p.mint_b),
            Pool::RaydiumCpmm(p) => (p.token_0_mint, p.token_1_mint),
            Pool::RaydiumClmm(p) => (p.token_mint_0, p.token_mint_1),
            Pool::DlmmPro(p) => (p.token_x_mint, p.token_y_mint),
        }
    }

    /// The pool's group and its pair (lo, hi) of mint indexes. `index` is the
    /// pool's position in the menu, for error messages; `pump` what a Pump
    /// group's own-quote set is derived from.
    pub(crate) fn group(&self, index: usize, mints: &MintCtx, pump: &PumpCtx) -> Result<(PoolGroup, u8, u8)> {
        let venue = self.venue();
        let key = self.key();
        let (first, second) = self.sides();
        let a = mints.index_of(&first).ok_or(SdkError::SideNotInMints { index, pool: key, mint: first })?;
        let b = mints.index_of(&second).ok_or(SdkError::SideNotInMints { index, pool: key, mint: second })?;
        if a == b {
            return Err(SdkError::SameSide { index, pool: key, idx: a });
        }
        let (lo, hi) = (a.min(b), a.max(b));
        // The SIDE bit: the pool's first side is the pair's higher mint
        // index. Pump is role-based and Ray V4 has no mint slots on chain, so
        // neither carries it.
        let side_bit = if a > b && !matches!(self, Pool::Pump(_) | Pool::RaydiumV4(_)) { FLAG_SIDE } else { 0 };
        let bad = |what: String| SdkError::Pool { index, what };
        let dyn_ok = |arrays: &[Pubkey], what: &str| -> Result<()> {
            if arrays.is_empty() {
                return Err(SdkError::NoDyn { index, n: 0 });
            }
            if arrays.len() > 8 {
                return Err(SdkError::TooManyDyn { index, n: arrays.len() });
            }
            for (i, x) in arrays.iter().enumerate() {
                if arrays[..i].contains(x) {
                    return Err(bad(format!("{what} {x} is listed twice")));
                }
            }
            Ok(())
        };
        let mut flags = side_bit;
        let (required, optional, dyn_): (Vec<AccountMeta>, Vec<AccountMeta>, Vec<Pubkey>) = match self {
            Pool::Dlmm(p) => {
                dyn_ok(&p.bin_arrays, "bin array")?;
                let mut opt = Vec::new();
                if let Some(bm) = p.bitmap_extension {
                    flags |= DLMM_FLAG_BITMAP_EXT;
                    opt.push(w(bm));
                }
                (vec![w(p.lb_pair), w(p.reserve_x), w(p.reserve_y), w(p.oracle)], opt, p.bin_arrays.clone())
            }
            Pool::Pump(p) => {
                // The quote side must be the role base: the program pins
                // PU_QUOTE_MINT to it and refuses the pool otherwise.
                let quote_idx = mints.index_of(&p.quote_mint).unwrap_or(u8::MAX);
                let role_base = pump_role_base(lo, hi);
                if quote_idx != role_base {
                    return Err(bad(format!(
                        "Pump quote mint {} is mint index {quote_idx}, the role base is mint index {role_base} \
                         (the base on a D / X pool, the bridge on an I pool)",
                        p.quote_mint
                    )));
                }
                if p.cashback_coin {
                    flags |= PUMP_FLAG_CASHBACK;
                }
                if p.third_party {
                    flags |= PUMP_FLAG_THIRD_PARTY;
                }
                if p.trade_v2 {
                    if p.cashback_coin {
                        return Err(SdkError::PumpV2Cashback { pool: p.pool });
                    }
                    flags |= PUMP_FLAG_V2;
                }
                let mut opt = Vec::new();
                let quote_program = mints.program_of(quote_idx);
                if let Some(creator) = p.coin_creator {
                    flags |= PUMP_FLAG_COIN_CREATOR;
                    let authority = pda::pump_coin_creator_vault_authority(&creator);
                    let vault_ata = pda::associated_token_address(&authority, &p.quote_mint, &quote_program);
                    opt.push(w(vault_ata));
                    opt.push(ro(authority));
                    opt.push(ro(pda::pump_pool_v2(&p.base_mint)));
                }
                // Quoted in the bridge mint: the venue block's quote-side
                // ATAs are of the base, so the group carries its own, in
                // the program's order (buyback; protocol fee on V1 form;
                // the user volume accumulator's on cashback).
                if role_base != 0 {
                    flags |= PUMP_FLAG_OWN_QUOTE;
                    let globals = pump.globals.ok_or(SdkError::MissingPumpGlobals)?;
                    opt.push(w(pda::associated_token_address(&globals.buyback_fee_recipient, &p.quote_mint, &quote_program)));
                    if !pump_is_v2(flags) {
                        opt.push(w(pda::associated_token_address(&globals.protocol_fee_recipient, &p.quote_mint, &quote_program)));
                    }
                    if p.cashback_coin {
                        let uva = pda::pump_user_volume_accumulator(&pump.payer);
                        opt.push(w(pda::associated_token_address(&uva, &p.quote_mint, &quote_program)));
                    }
                }
                (vec![w(p.pool), w(p.pool_base_token_account), w(p.pool_quote_token_account)], opt, Vec::new())
            }
            Pool::DammV2(p) => (vec![w(p.pool), w(p.token_a_vault), w(p.token_b_vault)], Vec::new(), Vec::new()),
            Pool::Orca(p) => {
                dyn_ok(&p.tick_arrays, "tick array")?;
                (vec![w(p.whirlpool), w(p.token_vault_a), w(p.token_vault_b), w(p.oracle)], Vec::new(), p.tick_arrays.clone())
            }
            Pool::RaydiumV4(p) => (vec![w(p.amm), w(p.coin_vault), w(p.pc_vault)], Vec::new(), Vec::new()),
            Pool::Tessera(p) => (vec![w(p.pool), ro(p.authority), w(p.vault_a), w(p.vault_b)], Vec::new(), Vec::new()),
            Pool::RaydiumCpmm(p) => (
                vec![w(p.pool), ro(p.amm_config), w(p.token_0_vault), w(p.token_1_vault), w(p.observation)],
                Vec::new(),
                Vec::new(),
            ),
            Pool::RaydiumClmm(p) => {
                dyn_ok(&p.tick_arrays, "tick array")?;
                let mut opt = Vec::new();
                if let Some(bm) = p.tickarray_bitmap_extension {
                    flags |= RAYCL_FLAG_BITMAP_EXT;
                    opt.push(w(bm));
                }
                (
                    vec![w(p.pool_state), ro(p.amm_config), w(p.token_vault_0), w(p.token_vault_1), w(p.observation)],
                    opt,
                    p.tick_arrays.clone(),
                )
            }
            Pool::DlmmPro(p) => {
                dyn_ok(&p.tick_arrays, "tick array")?;
                let mut opt = Vec::new();
                if let Some(bm) = p.bitmap_extension {
                    flags |= DPRO_FLAG_BITMAP_EXT;
                    opt.push(w(bm));
                }
                (
                    vec![w(p.pool), w(p.reserve_x), w(p.reserve_y), w(p.oracle)],
                    opt,
                    p.tick_arrays.clone(),
                )
            }
        };
        let g = PoolGroup { venue: venue as u8, flags, program: venue.program(), required, optional, dyn_ };
        g.check()?;
        Ok((g, lo, hi))
    }
}

/// Pump's venue-block singletons for an instruction: the program constants,
/// the payer's user volume accumulator, the buyback recipient's quote
/// account, and the V1 extras when `v1`. `quote_mint` / `quote_program` are
/// the instruction BASE's (classic Token): every Pump pool quoted in the base
/// reads these; a pool quoted in the bridge mint carries its own set in its
/// group (PUMP_FLAG_OWN_QUOTE). The V1 extras follow the "any V1 pool" rule
/// even when that pool is bridge-quoted: the two base-mint ATAs then sit in
/// the block unread, real accounts rather than fillers.
pub(crate) fn pump_singletons(
    payer: &Pubkey,
    quote_mint: &Pubkey,
    quote_program: &Pubkey,
    globals: &PumpGlobals,
    v1: bool,
) -> PumpSingletons {
    let uva = pda::pump_user_volume_accumulator(payer);
    PumpSingletons {
        global_config: PUMP_GLOBAL_CONFIG,
        event_authority: PUMP_EVENT_AUTHORITY,
        fee_config: PUMP_FEE_CONFIG,
        user_vol_accumulator: uva,
        buyback_fee_recipient_ta: pda::associated_token_address(&globals.buyback_fee_recipient, quote_mint, quote_program),
        v1: v1.then(|| PumpV1Extras {
            protocol_fee_recipient: globals.protocol_fee_recipient,
            protocol_fee_recipient_ta: pda::associated_token_address(&globals.protocol_fee_recipient, quote_mint, quote_program),
            buyback_fee_recipient: globals.buyback_fee_recipient,
            user_vol_acc_quote_ata: pda::associated_token_address(&uva, quote_mint, quote_program),
            // V1 form only (PumpSwap V2 takes neither).
            fee_program: PUMP_FEE_PROGRAM,
            global_vol_accumulator: PUMP_GLOBAL_VOLUME_ACCUMULATOR,
        }),
    }
}

/// The venue blocks of a menu, one per distinct venue in venue-id order.
/// `pump` = (the base mint, its token program, globals) when Pump is in the
/// menu; `pump_v1` = any Pump pool is V1 form.
pub(crate) fn venue_blocks_of(
    venues: &[u8],
    payer: &Pubkey,
    pump: Option<(Pubkey, Pubkey, PumpGlobals)>,
    pump_v1: bool,
) -> Result<Vec<VenueBlock>> {
    let mut sorted: Vec<u8> = venues.to_vec();
    sorted.sort_unstable();
    sorted.dedup();
    let mut out = Vec::with_capacity(sorted.len());
    for v in sorted {
        let id = VenueId::from_u8(v).ok_or(SdkError::UnknownVenue { index: 0, venue: v })?;
        let block = match id {
            VenueId::Dlmm => venue_block(v, METEORA_DLMM, &[METEORA_DLMM_EVENT_AUTHORITY], None)?,
            VenueId::Pump => {
                let (qm, qp, g) = pump.ok_or(SdkError::MissingPumpGlobals)?;
                let s = pump_singletons(payer, &qm, &qp, &g, pump_v1);
                venue_block(v, PUMP_AMM, &[], Some(&s))?
            }
            // The Instructions sysvar is this venue's singleton (no header slot).
            VenueId::DammV2 => venue_block(v, METEORA_DAMM_V2, &[METEORA_DAMM_V2_POOL_AUTHORITY, METEORA_DAMM_V2_EVENT_AUTHORITY, INSTRUCTIONS_SYSVAR], None)?,
            VenueId::Orca => venue_block(v, ORCA_WHIRLPOOL, &[], None)?,
            VenueId::RaydiumV4 => venue_block(v, RAYDIUM_AMM_V4, &[RAYDIUM_AMM_V4_AUTHORITY], None)?,
            VenueId::Tessera => venue_block(v, TESSERA_V, &[INSTRUCTIONS_SYSVAR], None)?,
            VenueId::RaydiumCpmm => venue_block(v, RAYDIUM_CPMM, &[RAYDIUM_CPMM_AUTHORITY], None)?,
            VenueId::RaydiumClmm => venue_block(v, RAYDIUM_CLMM, &[], None)?,
            VenueId::DlmmPro => venue_block(v, METEORA_DLMM_PRO, &[METEORA_DLMM_PRO_POOL_AUTHORITY, METEORA_DLMM_PRO_EVENT_AUTHORITY], None)?,
        };
        out.push(block);
    }
    Ok(out)
}
