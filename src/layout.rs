//! Layout v2: the account list of a router / MULTI instruction, derived.
//!
//! Nothing in this file is a hand-numbered slot. The list is the concatenation
//! of four parts whose lengths follow from the instruction data:
//!
//!   1. a FIXED HEADER of 11 slots (payer, base mint, base ATA, fee account,
//!      vault state, vault ATA, Token, Token-2022, System, ATA, Memo) that
//!      never moves;
//!   2. MINT BLOCKS, 2 slots per non-base mint (the mint, the payer's ATA);
//!   3. VENUE BLOCKS, one per distinct venue in the menu, venue-id order: the
//!      venue program and its singletons, listed once;
//!   4. POOL GROUPS, one per pool in pool-table order: the venue program as a
//!      MARKER, the pool's own accounts, the optional accounts the flag bits
//!      add, then its bin / tick arrays.
//!
//! No filler of any kind. Our program id never appears in the list. The only
//! repeats the program accepts are the group markers (each repeats its venue
//! block's program) and a readonly account two pools share.
//!
//! This mirrors the program's layout tables. The program recomputes the same arithmetic at parse and refuses a list whose
//! total differs (error 130), so a disagreement between this file and the
//! program is a clean reject, never a wrong read.

use solana_instruction::AccountMeta;
use solana_pubkey::Pubkey;

use crate::constants::*;
use crate::error::{Result, SdkError};

// ---- the fixed header -----------------------------------------------------

pub const H_PAYER: usize = 0;
pub const H_BASE_MINT: usize = 1;
pub const H_BASE_ATA: usize = 2;
pub const H_FEE: usize = 3;
pub const H_VAULT_STATE: usize = 4;
pub const H_VAULT_ATA: usize = 5;
pub const H_TOKEN: usize = 6;
pub const H_TOKEN_2022: usize = 7;
pub const H_SYSTEM: usize = 8;
pub const H_ATA_PROGRAM: usize = 9;
pub const H_MEMO: usize = 10;
// 11 slots. The Instructions sysvar is laid in the DAMM
// v2 / Tessera venue block, only when such a pool is in the menu.
pub const HEADER_LEN: usize = 11;
pub const MINT_BLOCK_LEN: usize = 2;

/// The venue table size, equal to the program's:
/// how many venue tags the plan indexes. Venue block positions are not on
/// the wire: both sides derive them from the tags present, in tag order, so
/// a menu without a new venue lays the list it always laid.
pub const VENUE_TABLE: usize = 16;

// ---- pool descriptor flag bits --------------------------------------------

/// Bit 6, every venue: the pool's FIRST side (DLMM token_x, DAMM / Orca /
/// Tessera mint_a, CPMM / CLMM token_0) is the pair's HIGHER mint index
/// (0 base, 1 token, 2 bridge). Pump needs no bit: its quote side is the
/// role base.
pub const FLAG_SIDE: u8 = 1 << 6;
/// Bit 7: this leg is priced at spot, no walk. Bridge (X) pools only.
pub const FLAG_CONSTANT: u8 = 1 << 7;
/// DLMM bit 0: the bin array bitmap extension is laid in the group.
pub const DLMM_FLAG_BITMAP_EXT: u8 = 1;
/// Raydium CLMM bit 0: the tick array bitmap extension is laid in the group.
pub const RAYCL_FLAG_BITMAP_EXT: u8 = 1;
/// Meteora DLMM Pro bit 0: the tick array bitmap extension is laid in the group.
pub const DPRO_FLAG_BITMAP_EXT: u8 = 1;
/// Pump bit 0: the coin creator vault ATA, its authority and pool_v2 are laid.
pub const PUMP_FLAG_COIN_CREATOR: u8 = 1;
/// Pump bit 1: the pool's coin is a cashback coin (fee model; lays nothing).
pub const PUMP_FLAG_CASHBACK: u8 = 1 << 1;
/// Pump bit 2: the pool is not canonical (its creator is not the bonding
/// curve's pool authority); it pays flat fees (fee model; lays nothing).
pub const PUMP_FLAG_THIRD_PARTY: u8 = 1 << 2;
/// Pump bit 3: trade the pool with PumpSwap V2 (the compact form).
pub const PUMP_FLAG_V2: u8 = 1 << 3;
/// Pump bit 4: the pool's QUOTE mint is the BRIDGE mint (an I pool), so its
/// group carries its own quote-side fee accounts: the buyback recipient's
/// quote ATA (w), plus the protocol fee recipient's quote ATA (w) when the
/// pool trades V1, plus the user volume accumulator's quote ATA (w) when the
/// coin is cashback. The venue block's copies are of the instruction base.
/// The program requires the bit on exactly such a pool and refuses it on
/// every other Pump pool (error 130); the SDK sets it itself from the pool's
/// mints, a caller never does.
pub const PUMP_FLAG_OWN_QUOTE: u8 = 1 << 4;

/// Venue ids as the wire carries them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(u8)]
pub enum VenueId {
    Dlmm = 0,
    Pump = 1,
    DammV2 = 2,
    Orca = 3,
    RaydiumV4 = 4,
    /// Defined by the layout, not routed by the deployed build (error 133).
    Tessera = 5,
    RaydiumCpmm = 6,
    RaydiumClmm = 7,
    /// Meteora DLMM Pro. Venue block: the program, the pool authority, the
    /// event authority.
    DlmmPro = 8,
}

impl VenueId {
    pub fn from_u8(v: u8) -> Option<VenueId> {
        Some(match v {
            0 => VenueId::Dlmm,
            1 => VenueId::Pump,
            2 => VenueId::DammV2,
            3 => VenueId::Orca,
            4 => VenueId::RaydiumV4,
            5 => VenueId::Tessera,
            6 => VenueId::RaydiumCpmm,
            7 => VenueId::RaydiumClmm,
            8 => VenueId::DlmmPro,
            _ => return None,
        })
    }

    pub fn program(self) -> Pubkey {
        match self {
            VenueId::Dlmm => METEORA_DLMM,
            VenueId::Pump => PUMP_AMM,
            VenueId::DammV2 => METEORA_DAMM_V2,
            VenueId::Orca => ORCA_WHIRLPOOL,
            VenueId::RaydiumV4 => RAYDIUM_AMM_V4,
            VenueId::Tessera => TESSERA_V,
            VenueId::RaydiumCpmm => RAYDIUM_CPMM,
            VenueId::RaydiumClmm => RAYDIUM_CLMM,
            VenueId::DlmmPro => METEORA_DLMM_PRO,
        }
    }
}

/// Is a Pump descriptor the V2 form (the compact group / venue block)?
/// Mirrors the program: V2 flag set and not cashback.
pub fn pump_is_v2(flags: u8) -> bool {
    flags & PUMP_FLAG_V2 != 0 && flags & PUMP_FLAG_CASHBACK == 0
}

/// The flag bits a venue's descriptor may carry at all. Anything else is
/// RouterMalformed (130) on chain.
pub fn flags_allowed(venue: u8) -> u8 {
    let common = FLAG_SIDE | FLAG_CONSTANT;
    match venue {
        0 => common | DLMM_FLAG_BITMAP_EXT,
        1 => common | PUMP_FLAG_COIN_CREATOR | PUMP_FLAG_CASHBACK | PUMP_FLAG_THIRD_PARTY | PUMP_FLAG_V2 | PUMP_FLAG_OWN_QUOTE,
        7 => common | RAYCL_FLAG_BITMAP_EXT,
        8 => common | DPRO_FLAG_BITMAP_EXT,
        _ => common,
    }
}

/// Required group accounts per venue (count; the order is the venue's table
/// in venues.rs).
pub fn required_len(venue: u8) -> Option<usize> {
    match venue {
        0 => Some(4), // lb_pair, reserve_x, reserve_y, oracle
        1 => Some(3), // pool, pool base vault, pool quote vault
        2 => Some(3), // pool, vault_a, vault_b
        3 => Some(4), // whirlpool, vault_a, vault_b, oracle
        4 => Some(3), // amm, coin_vault, pc_vault
        5 => Some(4), // pool, authority, vault_a, vault_b
        6 => Some(5), // pool, amm_config, vault_0, vault_1, observation
        7 => Some(5), // pool_state, amm_config, vault_0, vault_1, observation
        8 => Some(4), // pool, reserve_x, reserve_y, oracle
        _ => None,
    }
}

/// Optional group accounts the flags add (count), in the laid order: the
/// presence bit's accounts, then the Pump own-quote set.
pub fn optional_len(venue: u8, flags: u8) -> usize {
    match venue {
        0 if flags & DLMM_FLAG_BITMAP_EXT != 0 => 1,
        1 => pump_optional_len(flags),
        7 if flags & RAYCL_FLAG_BITMAP_EXT != 0 => 1,
        8 if flags & DPRO_FLAG_BITMAP_EXT != 0 => 1,
        _ => 0,
    }
}

/// Pump's optionals: the creator trio (b0), then under b4 the buyback quote
/// ATA, the protocol fee quote ATA (V1 form only) and the user volume
/// accumulator's quote ATA (cashback only).
pub fn pump_optional_len(flags: u8) -> usize {
    let creator = if flags & PUMP_FLAG_COIN_CREATOR != 0 { 3 } else { 0 };
    let own = if flags & PUMP_FLAG_OWN_QUOTE != 0 {
        1 + usize::from(!pump_is_v2(flags)) + usize::from(flags & PUMP_FLAG_CASHBACK != 0)
    } else {
        0
    };
    creator + own
}

/// Does the venue carry dynamic accounts (bin / tick arrays)?
pub fn has_dyn(venue: u8) -> bool {
    matches!(venue, 0 | 3 | 7 | 8)
}

/// The venue block's length: the program plus its singletons; Pump adds the
/// six V1 extras when any Pump pool of the instruction is V1 form.
pub fn venue_block_len(venue: u8, pump_v1_extras: bool) -> Option<usize> {
    match venue {
        0 => Some(2), // program, event authority
        1 => Some(6 + if pump_v1_extras { 6 } else { 0 }),
        2 => Some(4), // program, pool authority, event authority, Instructions sysvar
        3 => Some(1),
        4 => Some(2), // program, authority
        5 => Some(2), // program, Instructions sysvar
        6 => Some(2), // program, authority
        7 => Some(1),
        8 => Some(3), // program, pool authority, event authority
        _ => None,
    }
}

/// Is the venue one the layout defines? A defined venue has a venue block
/// row; no literal bound, so the next venue needs no edit here.
pub fn venue_known(venue: u8) -> bool {
    (venue as usize) < VENUE_TABLE && venue_block_len(venue, false).is_some()
}

/// Does the deployed build (v203) route the venue? Every venue the layout
/// defines except Tessera V (5), which the build was compiled without: a pool
/// table naming it is refused with RouterVenueOff (133) before any account
/// is read.
pub fn venue_routed(venue: u8) -> bool {
    venue_known(venue) && venue != VenueId::Tessera as u8
}

/// Length of one pool's group: marker + required + the optionals the flags
/// select + n_dyn. None for a shape the layout does not define.
pub fn group_len(venue: u8, flags: u8, n_dyn: u8) -> Option<usize> {
    if !venue_known(venue) || flags & !flags_allowed(venue) != 0 {
        return None;
    }
    if n_dyn != 0 && !has_dyn(venue) {
        return None;
    }
    Some(1 + required_len(venue)? + optional_len(venue, flags) + n_dyn as usize)
}

/// Where everything sits for one router shape: the pure arithmetic the
/// program's parser does. `shared_venue_blocks` is Some when the MULTI layer
/// laid the venue blocks (the set then lays no header and no venue block; its
/// mint blocks start at `start`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    pub total: usize,
    pub mint_blocks: usize,
    pub venue_block: [Option<usize>; VENUE_TABLE],
    pub pump_v1_extras: bool,
    pub group_start: Vec<usize>,
    pub group_len: Vec<usize>,
}

pub fn plan_v2(
    start: usize,
    lay_header: bool,
    e_mints: usize,
    pools: &[(u8, u8, u8)],
    shared_venue_blocks: Option<&[Option<usize>; VENUE_TABLE]>,
) -> Result<Plan> {
    if pools.is_empty() || pools.len() > 4 {
        return Err(SdkError::Layout(format!("{} pools, need 1..=4", pools.len())));
    }
    if e_mints == 0 || e_mints > 2 {
        return Err(SdkError::Layout(format!("{e_mints} non-base mints, need 1 or 2")));
    }
    let mut at = start + if lay_header { HEADER_LEN } else { 0 };
    let mint_blocks = at;
    at += MINT_BLOCK_LEN * e_mints;
    let pump_v1_extras = pools.iter().any(|&(v, f, _)| v == 1 && !pump_is_v2(f));
    let mut venue_block = [None; VENUE_TABLE];
    match shared_venue_blocks {
        Some(vb) => venue_block = *vb,
        None => {
            for v in 0..VENUE_TABLE as u8 {
                if pools.iter().any(|p| p.0 == v) {
                    venue_block[v as usize] = Some(at);
                    at += venue_block_len(v, pump_v1_extras).ok_or_else(|| SdkError::Layout(format!("venue {v}")))?;
                }
            }
        }
    }
    let mut group_start = Vec::with_capacity(pools.len());
    let mut group_lens = Vec::with_capacity(pools.len());
    for (k, &(venue, flags, n_dyn)) in pools.iter().enumerate() {
        let len = group_len(venue, flags, n_dyn).ok_or_else(|| {
            SdkError::Layout(format!(
                "pool {k}: venue {venue} flags {flags:#04x} n_dyn {n_dyn} is not a group the layout defines"
            ))
        })?;
        group_start.push(at);
        group_lens.push(len);
        at += len;
    }
    if at > u8::MAX as usize + 1 {
        return Err(SdkError::Layout(format!("{at} accounts, over the 256 an instruction can index")));
    }
    Ok(Plan { total: at, mint_blocks, venue_block, pump_v1_extras, group_start, group_len: group_lens })
}

// ---- the parts ------------------------------------------------------------

/// The 11 fixed header accounts. The vault pair is ALWAYS laid; `flash`
/// makes the vault ATA writable (the program checks writability against the
/// flash flag, error 140).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HeaderAccounts {
    pub payer: Pubkey,
    pub base_mint: Pubkey,
    pub base_ata: Pubkey,
    pub fee_account: Pubkey,
    pub vault_state: Pubkey,
    pub vault_ata: Pubkey,
    pub flash: bool,
}

#[inline]
fn w(a: &mut Vec<AccountMeta>, k: Pubkey) {
    a.push(AccountMeta::new(k, false));
}
#[inline]
fn ro(a: &mut Vec<AccountMeta>, k: Pubkey) {
    a.push(AccountMeta::new_readonly(k, false));
}

pub fn push_header(a: &mut Vec<AccountMeta>, h: &HeaderAccounts) {
    a.push(AccountMeta::new(h.payer, true));
    ro(a, h.base_mint);
    w(a, h.base_ata);
    w(a, h.fee_account);
    ro(a, h.vault_state);
    if h.flash { w(a, h.vault_ata) } else { ro(a, h.vault_ata) }
    ro(a, SPL_TOKEN);
    ro(a, SPL_TOKEN_2022);
    ro(a, SYSTEM_PROGRAM);
    ro(a, ATA_PROGRAM);
    ro(a, MEMO_PROGRAM);
}

/// One non-base mint: the mint (readonly) and the payer's ATA of it (writable).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MintBlock {
    pub mint: Pubkey,
    pub ata: Pubkey,
}

/// One venue's block: the program first, then its singletons (and Pump's V1
/// extras when any Pump pool is V1 form), in the program's table order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VenueBlock {
    pub venue: u8,
    pub metas: Vec<AccountMeta>,
}

/// Pump's singletons: the program constants and the per-payer accounts.
/// `v1` carries the six extras appended when any Pump pool is V1 form
/// (the fee program and the global volume accumulator are among
/// them; PumpSwap V2 takes neither).
/// The quote ATAs here (buyback, protocol fee, user volume accumulator) are
/// of the instruction BASE mint; a Pump pool quoted in the bridge mint
/// carries its own in its group (PUMP_FLAG_OWN_QUOTE).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PumpSingletons {
    pub global_config: Pubkey,
    pub event_authority: Pubkey,
    pub fee_config: Pubkey,
    pub user_vol_accumulator: Pubkey,
    pub buyback_fee_recipient_ta: Pubkey,
    pub v1: Option<PumpV1Extras>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PumpV1Extras {
    pub protocol_fee_recipient: Pubkey,
    pub protocol_fee_recipient_ta: Pubkey,
    pub buyback_fee_recipient: Pubkey,
    pub user_vol_acc_quote_ata: Pubkey,
    pub fee_program: Pubkey,
    pub global_vol_accumulator: Pubkey,
}

/// The venue block of `venue`: program + singletons, the program's order and
/// writability. `singletons` are the venue's constants in table order (DLMM:
/// event authority; DAMM: pool authority, event authority, Instructions
/// sysvar; Ray V4 / CPMM: authority; Tessera: Instructions sysvar; Orca /
/// CLMM: none); `pump` the resolved Pump
/// singletons (venue 1 only).
pub fn venue_block(venue: u8, program: Pubkey, singletons: &[Pubkey], pump: Option<&PumpSingletons>) -> Result<VenueBlock> {
    let mut metas = vec![AccountMeta::new_readonly(program, false)];
    if venue == 1 {
        let p = pump.ok_or_else(|| SdkError::Layout("Pump venue block needs its singletons".into()))?;
        metas.push(AccountMeta::new_readonly(p.global_config, false));
        metas.push(AccountMeta::new_readonly(p.event_authority, false));
        metas.push(AccountMeta::new_readonly(p.fee_config, false));
        metas.push(AccountMeta::new(p.user_vol_accumulator, false));
        metas.push(AccountMeta::new(p.buyback_fee_recipient_ta, false));
        if let Some(x) = p.v1 {
            metas.push(AccountMeta::new_readonly(x.protocol_fee_recipient, false));
            metas.push(AccountMeta::new(x.protocol_fee_recipient_ta, false));
            metas.push(AccountMeta::new_readonly(x.buyback_fee_recipient, false));
            metas.push(AccountMeta::new(x.user_vol_acc_quote_ata, false));
            metas.push(AccountMeta::new_readonly(x.fee_program, false));
            metas.push(AccountMeta::new_readonly(x.global_vol_accumulator, false));
        }
    } else {
        for s in singletons {
            metas.push(AccountMeta::new_readonly(*s, false));
        }
    }
    let want = venue_block_len(venue, pump.map_or(false, |p| p.v1.is_some()));
    if Some(metas.len()) != want {
        return Err(SdkError::Layout(format!("venue {venue} block has {} accounts, the layout wants {want:?}", metas.len())));
    }
    Ok(VenueBlock { venue, metas })
}

/// One pool's group: the marker (the venue program, readonly), the required
/// accounts in table order, the optionals the flags add, the dynamic arrays
/// (writable). `flags` carries the presence bits, the semantic bits, the SIDE
/// bit and the CONSTANT bit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PoolGroup {
    pub venue: u8,
    pub flags: u8,
    pub program: Pubkey,
    pub required: Vec<AccountMeta>,
    pub optional: Vec<AccountMeta>,
    pub dyn_: Vec<Pubkey>,
}

impl PoolGroup {
    pub fn n_dyn(&self) -> u8 {
        self.dyn_.len() as u8
    }
    pub fn len(&self) -> usize {
        1 + self.required.len() + self.optional.len() + self.dyn_.len()
    }
    pub fn metas(&self) -> Vec<AccountMeta> {
        let mut m = Vec::with_capacity(self.len());
        m.push(AccountMeta::new_readonly(self.program, false));
        m.extend(self.required.iter().cloned());
        m.extend(self.optional.iter().cloned());
        for d in &self.dyn_ {
            m.push(AccountMeta::new(*d, false));
        }
        m
    }
    /// The group agrees with the layout tables (lengths, marker program).
    pub fn check(&self) -> Result<()> {
        let want = group_len(self.venue, self.flags, self.n_dyn()).ok_or_else(|| {
            SdkError::Layout(format!(
                "group venue {} flags {:#04x} n_dyn {}: not a layout group",
                self.venue, self.flags, self.n_dyn()
            ))
        })?;
        if want != self.len() {
            return Err(SdkError::Layout(format!(
                "group venue {} flags {:#04x}: {} accounts laid ({} required, {} optional, {} dyn), the layout derives {want}",
                self.venue, self.flags, self.len(), self.required.len(), self.optional.len(), self.dyn_.len()
            )));
        }
        if self.dyn_.len() > 8 {
            return Err(SdkError::Layout(format!("group venue {}: {} dynamic accounts, the wire allows 8", self.venue, self.dyn_.len())));
        }
        if let Some(v) = VenueId::from_u8(self.venue) {
            if self.program != v.program() {
                return Err(SdkError::Layout(format!(
                    "group venue {}: marker {} is not the venue program {} (error 143 on chain)",
                    self.venue, self.program, v.program()
                )));
            }
        }
        Ok(())
    }
}

/// The whole account list of a plain router: header 11, mint blocks, venue
/// blocks (venue-id order, one per distinct venue), groups in pool order.
/// Refuses a venue block set that does not match the groups' venues, a group
/// the layout does not define, a laid total that differs from the plan, and
/// anything audit_v2 refuses.
pub fn accounts_v2(h: &HeaderAccounts, mints: &[MintBlock], venue_blocks: &[VenueBlock], groups: &[PoolGroup]) -> Result<Vec<AccountMeta>> {
    let mut a: Vec<AccountMeta> = Vec::new();
    push_header(&mut a, h);
    accounts_v2_tail(&mut a, mints, Some(venue_blocks), groups)?;
    let pools: Vec<(u8, u8, u8)> = groups.iter().map(|g| (g.venue, g.flags, g.n_dyn())).collect();
    let plan = plan_v2(0, true, mints.len(), &pools, None)?;
    if plan.total != a.len() {
        return Err(SdkError::Layout(format!("{} accounts laid, the layout derives {}", a.len(), plan.total)));
    }
    audit_v2(&a, h, venue_blocks)?;
    Ok(a)
}

/// Mint blocks, [venue blocks], groups: the part after the header. The MULTI
/// layer calls it per set with `venue_blocks = None` (the union blocks are
/// laid once by the assembler).
pub fn accounts_v2_tail(a: &mut Vec<AccountMeta>, mints: &[MintBlock], venue_blocks: Option<&[VenueBlock]>, groups: &[PoolGroup]) -> Result<()> {
    if mints.is_empty() || mints.len() > 2 {
        return Err(SdkError::Layout(format!("{} mint blocks, need 1 or 2", mints.len())));
    }
    for m in mints {
        ro(a, m.mint);
        w(a, m.ata);
    }
    if let Some(blocks) = venue_blocks {
        let mut venues: Vec<u8> = groups.iter().map(|g| g.venue).collect();
        venues.sort_unstable();
        venues.dedup();
        let have: Vec<u8> = blocks.iter().map(|b| b.venue).collect();
        if have != venues {
            return Err(SdkError::Layout(format!(
                "venue blocks {have:?} do not match the groups' venues {venues:?} (venue-id order, one each)"
            )));
        }
        let extras = groups.iter().any(|g| g.venue == 1 && !pump_is_v2(g.flags));
        for b in blocks {
            if Some(b.metas.len()) != venue_block_len(b.venue, extras) {
                return Err(SdkError::Layout(format!(
                    "venue {} block has {} accounts, the layout wants {:?} (Pump V1 extras {extras})",
                    b.venue, b.metas.len(), venue_block_len(b.venue, extras)
                )));
            }
            a.extend(b.metas.iter().cloned());
        }
    }
    for g in groups {
        g.check()?;
        a.extend(g.metas());
    }
    Ok(())
}

/// The no-filler / no-repeat rule, a hard error naming the slot. No account
/// is the System program except header slot 8; no account is our program id;
/// the fee slot is not the vault ATA and not the base ATA; the payer is the
/// only signer; no key appears twice except a group marker (which repeats its
/// venue block's program) or a readonly account two pools share (same
/// writability both times).
pub fn audit_v2(a: &[AccountMeta], h: &HeaderAccounts, venue_blocks: &[VenueBlock]) -> Result<()> {
    let programs: Vec<Pubkey> = venue_blocks.iter().filter_map(|b| b.metas.first().map(|m| m.pubkey)).collect();
    if h.fee_account == h.vault_ata {
        return Err(SdkError::Audit("header slot 3 (fee account) is the vault ATA (slot 5)".into()));
    }
    if h.fee_account == h.base_ata {
        return Err(SdkError::Audit("header slot 3 (fee account) is the payer's base ATA (slot 2); the program refuses it (99)".into()));
    }
    for (i, m) in a.iter().enumerate() {
        if m.is_signer && i != H_PAYER {
            return Err(SdkError::Audit(format!("slot {i} is a signer; only the payer at slot 0 signs")));
        }
        if m.pubkey == SYSTEM_PROGRAM && i != H_SYSTEM {
            return Err(SdkError::Audit(format!("slot {i} is the System program (a filler); only header slot {H_SYSTEM} may be")));
        }
        if m.pubkey == PROGRAM_ID {
            return Err(SdkError::Audit(format!("slot {i} is our own program id; layout v2 never lists it")));
        }
        if let Some(j) = a[..i].iter().position(|p| p.pubkey == m.pubkey) {
            if !programs.contains(&m.pubkey) && (m.is_writable || a[j].is_writable) {
                return Err(SdkError::Audit(format!(
                    "slot {i} repeats slot {j} ({}); only a group marker or a shared readonly account may repeat",
                    m.pubkey
                )));
            }
            if m.is_writable != a[j].is_writable {
                return Err(SdkError::Audit(format!("slot {i} repeats slot {j} with a different writability")));
            }
        }
    }
    Ok(())
}

/// Distinct keys against the per-transaction lock ceiling. The message
/// dedupes repeated pubkeys, so repeats (the markers) do not count.
pub fn check_account_locks(metas: &[AccountMeta], what: &'static str) -> Result<()> {
    let mut uniq: Vec<Pubkey> = Vec::with_capacity(metas.len());
    for m in metas {
        if !uniq.contains(&m.pubkey) {
            uniq.push(m.pubkey);
        }
    }
    if uniq.len() > MAX_TX_ACCOUNT_LOCKS {
        return Err(SdkError::TooManyAccounts { what, n: uniq.len(), max: MAX_TX_ACCOUNT_LOCKS });
    }
    Ok(())
}
