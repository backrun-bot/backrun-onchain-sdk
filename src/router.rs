//! The router builder: describe a menu, get the instruction(s).
//!
//! A menu is the base, the token (and a bridge mint on a 3-leg shape), 2..=4
//! pools with named accounts, a size ceiling and a profit floor. The program
//! ranks every route the menu admits on chain, sizes the winner and fires it,
//! or skips when nothing clears fee + min_profit.

use solana_instruction::Instruction;
use solana_pubkey::Pubkey;

use crate::base::Base;
use crate::capital::CapitalMode;
use crate::compute::{ix_entry_budget, ComputeBudget};
use crate::constants::{PROGRAM_ID, SPL_TOKEN, SPL_TOKEN_2022};
use crate::error::{Result, SdkError};
use crate::estimate::{CycleQuote, RouteQuote};
use crate::kamino;
use crate::layout::{accounts_v2, check_account_locks, pump_is_v2, HeaderAccounts, MintBlock, PoolGroup, VenueId, FLAG_CONSTANT, PUMP_FLAG_OWN_QUOTE};
use crate::pda;
use crate::venues::{venue_blocks_of, MintCtx, Pool, PumpCtx, PumpGlobals};
use crate::wire::{self, RouterHeader, RouterPool, Role, RouterExt};

/// A non-base mint and the token program that owns it (Token or Token-2022).
/// The program is part of the payer's ATA address, so it has to be right.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TokenMint {
    pub mint: Pubkey,
    pub token_program: Pubkey,
}

impl TokenMint {
    pub fn new(mint: Pubkey, token_program: Pubkey) -> Self {
        TokenMint { mint, token_program }
    }
    pub fn classic(mint: Pubkey) -> Self {
        TokenMint { mint, token_program: SPL_TOKEN }
    }
    pub fn token_2022(mint: Pubkey) -> Self {
        TokenMint { mint, token_program: SPL_TOKEN_2022 }
    }
    fn check(&self) -> Result<()> {
        if self.token_program != SPL_TOKEN && self.token_program != SPL_TOKEN_2022 {
            return Err(SdkError::MintProgram(self.mint, self.token_program));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MenuPool {
    pub pool: Pool,
    /// Price this leg at its current spot, no walk. Bridge (X) pools only.
    /// The program ignores it on a DLMM Pro pool (that leg is always walked).
    pub constant: bool,
}

/// What one router fire ranks: the mints, the pools, the size and floor,
/// and the optional knobs. Shared by the single-fire builder and the MULTI
/// sets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Menu {
    pub token: Option<TokenMint>,
    pub bridge: Option<TokenMint>,
    pub pools: Vec<MenuPool>,
    pub pump_globals: Option<PumpGlobals>,
    /// Size ceiling in base units; the program sizes each route at or below
    /// it (the exact leg-1 input when fixed_size). Never 0.
    pub amount_ceiling: u64,
    /// Profit floor in base units, NET of the protocol fee: the program
    /// reverts (error 50) unless gross >= fee + min_profit.
    pub min_profit: u64,
    /// LEGACY, leave it 0 (README, Legacy compute knobs). In units of 100 CU.
    #[deprecated(note = "legacy tuning value, do not set it: the program's own compute values are measured on a very large set of real trades, and a hand-picked one makes it trade smaller or fail. Use estimate_compute / estimate_cycle and with_reserve instead")]
    pub cu_tail: u16,
    /// Fire amount_ceiling on the ONE route the pins leave, no sizing.
    pub fixed_size: bool,
    pub ext: RouterExt,
}

impl Default for Menu {
    #[allow(deprecated)]
    fn default() -> Self {
        Menu {
            token: None,
            bridge: None,
            pools: Vec::new(),
            pump_globals: None,
            amount_ceiling: 0,
            min_profit: 0,
            cu_tail: 0,
            fixed_size: false,
            ext: RouterExt::default(),
        }
    }
}

impl Menu {
    pub fn new() -> Self {
        Menu::default()
    }
    /// Mint index 1: the token every 2-leg route passes through.
    pub fn token(mut self, token: TokenMint) -> Self {
        self.token = Some(token);
        self
    }
    /// Mint index 2: the bridge asset of a 3-leg shape (USDC under a wSOL
    /// base, wSOL under a USDC base, or a token). Setting it makes the shape
    /// 3-leg: the pools must then form a D / I / X cycle.
    pub fn bridge(mut self, bridge: TokenMint) -> Self {
        self.bridge = Some(bridge);
        self
    }
    pub fn pool(mut self, pool: Pool) -> Self {
        self.pools.push(MenuPool { pool, constant: false });
        self
    }
    /// A bridge (X) pool priced at spot with no walk.
    pub fn constant_pool(mut self, pool: Pool) -> Self {
        self.pools.push(MenuPool { pool, constant: true });
        self
    }
    pub fn pump_globals(mut self, g: PumpGlobals) -> Self {
        self.pump_globals = Some(g);
        self
    }
    pub fn amount_ceiling(mut self, base_units: u64) -> Self {
        self.amount_ceiling = base_units;
        self
    }
    pub fn min_profit(mut self, base_units: u64) -> Self {
        self.min_profit = base_units;
        self
    }
    /// LEGACY, do not call it (README, Legacy compute knobs).
    #[deprecated(note = "legacy tuning value, do not set it: the program's own compute values are measured on a very large set of real trades, and a hand-picked one makes it trade smaller or fail. Use estimate_compute / estimate_cycle and with_reserve instead")]
    #[allow(deprecated)]
    pub fn cu_tail(mut self, units_of_100_cu: u16) -> Self {
        self.cu_tail = units_of_100_cu;
        self
    }
    pub fn fixed_size(mut self, on: bool) -> Self {
        self.fixed_size = on;
        self
    }
    pub fn ext(mut self, ext: RouterExt) -> Self {
        self.ext = ext;
        self
    }

    fn three_legs(&self) -> bool {
        self.bridge.is_some()
    }

    /// Resolve the menu against a payer and base: the account list after the
    /// header and the pool table. Pure; no RPC.
    pub(crate) fn resolve(&self, payer: &Pubkey, base: Base) -> Result<ResolvedMenu> {
        let n = self.pools.len();
        let three = self.three_legs();
        if n < 2 || n > 4 || (three && n < 3) {
            return Err(SdkError::PoolCount(n));
        }
        if self.amount_ceiling == 0 {
            return Err(SdkError::ZeroCeiling);
        }
        let token = self.token.ok_or(SdkError::NoTokenMint)?;
        token.check()?;
        if token.mint == base.mint() {
            return Err(SdkError::TokenIsBase);
        }
        if let Some(b) = self.bridge {
            b.check()?;
            if b.mint == token.mint || b.mint == base.mint() {
                return Err(SdkError::BridgeNotDistinct(b.mint));
            }
        }
        let mints = MintCtx {
            base: base.mint(),
            token: token.mint,
            token_program: token.token_program,
            bridge: self.bridge.map(|b| b.mint),
            bridge_program: self.bridge.map(|b| b.token_program).unwrap_or(SPL_TOKEN),
        };

        let mut groups: Vec<PoolGroup> = Vec::with_capacity(n);
        let mut router_pools: Vec<RouterPool> = Vec::with_capacity(n);
        let (mut n_d, mut n_i, mut n_x) = (0usize, 0usize, 0usize);
        let mut pump: Option<(Pubkey, Pubkey, PumpGlobals)> = None;
        let mut pump_v1 = false;
        let pump_ctx = PumpCtx { payer: *payer, globals: self.pump_globals };
        for (k, mp) in self.pools.iter().enumerate() {
            let key = mp.pool.key();
            if self.pools[..k].iter().any(|o| o.pool.key() == key) {
                return Err(SdkError::DuplicatePool { index: k, pool: key });
            }
            let (mut g, lo, hi) = mp.pool.group(k, &mints, &pump_ctx)?;
            let role = RouterPool { venue: g.venue, flags: 0, n_dyn: 0, mint_a: lo, mint_b: hi }
                .role()
                .ok_or(SdkError::NoRole { index: k, lo, hi })?;
            if !three && role != Role::Direct {
                return Err(SdkError::NoRole { index: k, lo, hi });
            }
            match role {
                Role::Direct => n_d += 1,
                Role::Intermediate => n_i += 1,
                Role::Bridge => n_x += 1,
            }
            if mp.constant {
                if role != Role::Bridge {
                    return Err(SdkError::ConstantNotOnBridge { index: k });
                }
                g.flags |= FLAG_CONSTANT;
            }
            if let Pool::Pump(p) = &mp.pool {
                let globals = self.pump_globals.ok_or(SdkError::MissingPumpGlobals)?;
                // The venue block's quote-side accounts are of the BASE
                // (every Pump pool not quoted in the bridge reads them).
                if pump.is_none() {
                    pump = Some((base.mint(), SPL_TOKEN, globals));
                }
                pump_v1 |= !pump_is_v2(g.flags);
                // The program's rule, re-checked on the laid flags: b4 iff
                // the pool is quoted in the bridge mint (its role base is 2).
                let set = g.flags & PUMP_FLAG_OWN_QUOTE != 0;
                let bridge_quoted = role == Role::Intermediate;
                if set != bridge_quoted {
                    return Err(SdkError::PumpOwnQuote { index: k, pool: p.pool, set, bridge_quoted });
                }
            }
            router_pools.push(RouterPool { venue: g.venue, flags: g.flags, n_dyn: g.n_dyn(), mint_a: lo, mint_b: hi });
            groups.push(g);
        }
        if three && (n_d == 0 || n_i == 0 || n_x == 0) {
            return Err(SdkError::IncompleteCycle { d: n_d, i: n_i, x: n_x });
        }
        let venues: Vec<u8> = groups.iter().map(|g| g.venue).collect();
        let venue_blocks = venue_blocks_of(&venues, payer, pump, pump_v1)?;
        let mut mint_blocks = vec![MintBlock {
            mint: token.mint,
            ata: pda::associated_token_address(payer, &token.mint, &token.token_program),
        }];
        if let Some(b) = self.bridge {
            mint_blocks.push(MintBlock { mint: b.mint, ata: pda::associated_token_address(payer, &b.mint, &b.token_program) });
        }
        Ok(ResolvedMenu { mint_blocks, venue_blocks, groups, router_pools, three_legs: three })
    }
}

/// A menu resolved to accounts: the part of the list after the header, and
/// the pool table.
#[derive(Debug, Clone)]
pub(crate) struct ResolvedMenu {
    pub mint_blocks: Vec<MintBlock>,
    pub venue_blocks: Vec<crate::layout::VenueBlock>,
    pub groups: Vec<PoolGroup>,
    pub router_pools: Vec<RouterPool>,
    pub three_legs: bool,
}

/// Lay one router instruction: the full account list and the wire. Used by
/// the single-fire builder and, per set, by the MULTI builder.
#[allow(deprecated)]
pub(crate) fn lay_router(
    menu: &Menu,
    resolved: &ResolvedMenu,
    hdr: &HeaderAccounts,
    base: Base,
    cu_budget: u32,
    min_profit: u64,
    no_fail: bool,
    flash: bool,
) -> Result<Instruction> {
    let accounts = accounts_v2(hdr, &resolved.mint_blocks, &resolved.venue_blocks, &resolved.groups)?;
    let header = RouterHeader {
        no_fail,
        flash_loan: flash,
        fixed_size: menu.fixed_size,
        extra_mints: if resolved.three_legs { 1 } else { 0 },
        three_legs: resolved.three_legs,
        base: base.byte(),
        cu_budget,
        min_profit,
        amount_ceiling: menu.amount_ceiling,
        cu_tail: menu.cu_tail,
        pools: resolved.router_pools.clone(),
        ext: menu.ext.clone(),
    };
    let data = wire::encode(&header)?;
    let derived = wire::derived_account_count(&header.pools, header.extra_mints);
    if derived != Some(accounts.len()) {
        return Err(SdkError::Layout(format!("{} accounts laid, the header derives {derived:?}", accounts.len())));
    }
    Ok(Instruction { program_id: PROGRAM_ID, accounts, data })
}

/// The instructions of one fire transaction, in order: the ComputeBudget
/// instructions, the Kamino borrow when that mode is on, the program
/// instruction, the Kamino repay. Durable-nonce or tip instructions the
/// caller adds must go AFTER the Kamino repay or BEFORE building, never in
/// between: the repay carries the borrow's instruction index.
#[derive(Debug, Clone)]
pub struct BuiltFire {
    pub instructions: Vec<Instruction>,
    /// Position of the program instruction in `instructions`.
    pub program_index: usize,
}

impl BuiltFire {
    pub fn program_instruction(&self) -> &Instruction {
        &self.instructions[self.program_index]
    }
}

/// Builds one router fire.
#[derive(Debug, Clone)]
pub struct RouterBuilder {
    payer: Pubkey,
    base: Base,
    menu: Menu,
    capital: CapitalMode,
    compute: Option<ComputeBudget>,
    no_fail: bool,
}

impl RouterBuilder {
    pub fn new(payer: Pubkey, base: Base) -> Self {
        RouterBuilder { payer, base, menu: Menu::new(), capital: CapitalMode::self_funded(), compute: None, no_fail: false }
    }
    pub fn menu(mut self, menu: Menu) -> Self {
        self.menu = menu;
        self
    }
    pub fn token(mut self, token: TokenMint) -> Self {
        self.menu.token = Some(token);
        self
    }
    pub fn bridge(mut self, bridge: TokenMint) -> Self {
        self.menu.bridge = Some(bridge);
        self
    }
    pub fn pool(mut self, pool: Pool) -> Self {
        self.menu.pools.push(MenuPool { pool, constant: false });
        self
    }
    pub fn constant_pool(mut self, pool: Pool) -> Self {
        self.menu.pools.push(MenuPool { pool, constant: true });
        self
    }
    pub fn pump_globals(mut self, g: PumpGlobals) -> Self {
        self.menu.pump_globals = Some(g);
        self
    }
    pub fn amount_ceiling(mut self, base_units: u64) -> Self {
        self.menu.amount_ceiling = base_units;
        self
    }
    pub fn min_profit(mut self, base_units: u64) -> Self {
        self.menu.min_profit = base_units;
        self
    }
    /// LEGACY, do not call it (README, Legacy compute knobs).
    #[deprecated(note = "legacy tuning value, do not set it: the program's own compute values are measured on a very large set of real trades, and a hand-picked one makes it trade smaller or fail. Use estimate_compute / estimate_cycle and with_reserve instead")]
    #[allow(deprecated)]
    pub fn cu_tail(mut self, units_of_100_cu: u16) -> Self {
        self.menu.cu_tail = units_of_100_cu;
        self
    }
    pub fn fixed_size(mut self, on: bool) -> Self {
        self.menu.fixed_size = on;
        self
    }
    pub fn ext(mut self, ext: RouterExt) -> Self {
        self.menu.ext = ext;
        self
    }
    pub fn capital(mut self, capital: CapitalMode) -> Self {
        self.capital = capital;
        self
    }
    /// The compute of the fire: `unit_limit` is what the program is told it may
    /// spend; the transaction's limit is that plus the reserve. Required.
    pub fn compute(mut self, compute: ComputeBudget) -> Self {
        self.compute = Some(compute);
        self
    }
    /// The compute this fire needs, from your quotes: `Menu::estimate_compute`
    /// with this builder's menu and capital mode. Pass it to `compute`.
    pub fn estimate_compute(&self, quotes: &[RouteQuote]) -> Result<u32> {
        self.menu.estimate_compute(quotes, &self.capital)
    }
    /// The same for the 3-hop cycles of a bridge menu: `Menu::estimate_cycle`
    /// with this builder's capital mode.
    pub fn estimate_cycle(&self, quotes: &[CycleQuote]) -> Result<u32> {
        self.menu.estimate_cycle(quotes, &self.capital)
    }
    /// true: a fire the program finds no arb for lands as a clean no-op
    /// (bundles). false (default): it reverts with SearchFoundNoArb (55),
    /// which also rolls a Kamino wrap back so no flash fee is paid.
    pub fn no_fail(mut self, on: bool) -> Self {
        self.no_fail = on;
        self
    }

    pub fn build(&self) -> Result<BuiltFire> {
        let compute = self.compute.ok_or(SdkError::NoSizerBudget(0))?;
        let kamino = self.capital.kamino_flash();
        let cu_budget = ix_entry_budget(compute.unit_limit);
        compute.tx_limit()?;
        if cu_budget == 0 {
            return Err(SdkError::NoSizerBudget(compute.unit_limit));
        }
        let hdr = self.capital.header_accounts(&self.payer, self.base)?;
        let resolved = self.menu.resolve(&self.payer, self.base)?;
        // The Kamino repay fee is paid after the guard window: fold it into
        // the floor so the guard covers it.
        let min_profit = match kamino {
            Some((ctx, amount)) => self.menu.min_profit.saturating_add(ctx.fee_lamports(amount)),
            None => self.menu.min_profit,
        };
        let ix = lay_router(&self.menu, &resolved, &hdr, self.base, cu_budget, min_profit, self.no_fail, self.capital.flash_on())?;
        check_account_locks(&ix.accounts, "router fire")?;
        let mut instructions = compute.instructions();
        let program_index;
        match kamino {
            None => {
                program_index = instructions.len();
                instructions.push(ix);
            }
            Some((ctx, amount)) => {
                let base_ata = hdr.base_ata;
                let borrow_index = instructions.len() as u8;
                instructions.push(kamino::flash_borrow_ix(ctx, self.payer, base_ata, amount));
                program_index = instructions.len();
                instructions.push(ix);
                instructions.push(kamino::flash_repay_ix(ctx, self.payer, base_ata, amount, borrow_index));
                kamino::verify_flash_indices(&instructions)?;
            }
        }
        Ok(BuiltFire { instructions, program_index })
    }
}

/// Which venues the deployed build (v203) routes: eight. Tessera V is not
/// among them (build() refuses it, the program would answer 133).
pub fn supported_venues() -> [VenueId; 8] {
    [
        VenueId::Dlmm,
        VenueId::Pump,
        VenueId::DammV2,
        VenueId::Orca,
        VenueId::RaydiumV4,
        VenueId::RaydiumCpmm,
        VenueId::RaydiumClmm,
        VenueId::DlmmPro,
    ]
}
