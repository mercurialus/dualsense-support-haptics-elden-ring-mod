//! Finds the player and equipped weapons in Elden Ring's memory.
//!
//! Struct offsets come from the `eldenring` crate 0.14.0. The two starting
//! addresses are found by code signature, so they aren't tied to one version;
//! they were checked against executable version 2.2.0.0.
use feedback::{Held, Snapshot, Weapon};

pub trait Memory {
    /// Fills `buffer` from `address`, or returns false if it can't.
    fn read_into(&self, address: u64, buffer: &mut [u8]) -> bool;

    fn bytes<const N: usize>(&self, address: u64) -> Option<[u8; N]> {
        let mut b = [0; N];
        self.read_into(address, &mut b).then_some(b)
    }
    fn i32(&self, address: u64) -> Option<i32> {
        self.bytes(address).map(i32::from_le_bytes)
    }
    fn u32(&self, address: u64) -> Option<u32> {
        self.bytes(address).map(u32::from_le_bytes)
    }
    fn u64(&self, address: u64) -> Option<u64> {
        self.bytes(address).map(u64::from_le_bytes)
    }
    /// Reads a pointer, treating null as missing.
    fn pointer(&self, address: u64) -> Option<u64> {
        self.u64(address).filter(|&p| p != 0)
    }
}

const ANY: i16 = -1;
/// mov rax,[WorldChrMan]; test rax,rax; jz; cmp [rax+..],rcx
const WORLD_CHR_MAN: &[i16] = &[
    0x48, 0x8B, 0x05, ANY, ANY, ANY, ANY, 0x48, 0x85, 0xC0, 0x74, 0x0F, 0x48, 0x39, 0x88,
];
/// mov rcx,[SoloParamRepository]; test rcx,rcx; jz; xor r8d,r8d
const SOLO_PARAMS: &[i16] = &[
    0x48, 0x8B, 0x0D, ANY, ANY, ANY, ANY, 0x48, 0x85, 0xC9, 0x0F, 0x84, ANY, ANY, ANY, ANY, 0x45,
    0x33, 0xC0,
];

const MAIN_PLAYER: u64 = 0x1E508;
const CHR_MODULES: u64 = 0x190;
const CHR_ASM: u64 = 0x638;

/// Addresses of the game's global pointers, relative to the executable.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Globals {
    world_chr_man: u32,
    solo_params: u32,
}

impl Globals {
    /// Searches code that is loaded at `code_rva`.
    pub fn find(code: &[u8], code_rva: u32) -> Option<Self> {
        Some(Self {
            world_chr_man: find_global(code, code_rva, WORLD_CHR_MAN)?,
            solo_params: find_global(code, code_rva, SOLO_PARAMS)?,
        })
    }

    /// Same, reading the code from a running game.
    pub fn find_in(memory: &impl Memory, base: u64) -> Option<Self> {
        let (rva, size) = text_section(memory, base)?;
        let mut code = vec![0; size as usize];
        for (i, chunk) in code.chunks_mut(1 << 20).enumerate() {
            // An unreadable chunk stays zeroed and simply won't match.
            memory.read_into(base + u64::from(rva) + ((i as u64) << 20), chunk);
        }
        Self::find(&code, rva)
    }
}

/// The global a signature refers to, if every match agrees on it.
fn find_global(code: &[u8], code_rva: u32, signature: &[i16]) -> Option<u32> {
    let mut found = None;
    for (i, window) in code.windows(signature.len()).enumerate() {
        if window.iter().zip(signature).all(|(&b, &s)| s == ANY || i16::from(b) == s) {
            let offset = u32::from_le_bytes(window[3..7].try_into().unwrap());
            let target = (code_rva + i as u32 + 7).wrapping_add(offset);
            if found.is_some_and(|f| f != target) {
                return None;
            }
            found = Some(target);
        }
    }
    found
}

/// Address and size of the first `.text` section.
fn text_section(memory: &impl Memory, base: u64) -> Option<(u32, u32)> {
    let pe = base + u64::from(memory.u32(base + 0x3C)?);
    let sections = u16::from_le_bytes(memory.bytes(pe + 6)?);
    let optional_size = u16::from_le_bytes(memory.bytes(pe + 20)?);
    let table = pe + 24 + u64::from(optional_size);
    (0..u64::from(sections)).map(|i| table + i * 40).find_map(|s| {
        (memory.bytes::<8>(s)? == *b".text\0\0\0")
            .then(|| Some((memory.u32(s + 12)?, memory.u32(s + 8)?)))?
    })
}

pub struct Game<M> {
    memory: M,
    base: u64,
    globals: Globals,
    weapons: Option<WeaponTable>,
    /// Left and right weapon IDs, for display.
    pub weapon_ids: [i32; 2],
    /// Why the last weapon lookup failed, if it did.
    pub weapon_error: Option<String>,
}

impl<M: Memory> Game<M> {
    pub fn new(memory: M, base: u64, globals: Globals) -> Self {
        Self { memory, base, globals, weapons: None, weapon_ids: [-1; 2], weapon_error: None }
    }

    pub fn memory(&self) -> &M {
        &self.memory
    }

    /// The local player, or `None` in menus and loading screens, or if the
    /// values don't make sense (for example on an incompatible version).
    pub fn player(&mut self) -> Option<Snapshot> {
        let m = &self.memory;
        let world = m.pointer(self.base + u64::from(self.globals.world_chr_man))?;
        let player = m.pointer(world + MAIN_PLAYER)?;
        let modules = m.pointer(player + CHR_MODULES)?;
        let data = m.pointer(modules)?;
        let action_flags = m.pointer(modules + 0x08)?;
        let asm = m.pointer(player + CHR_ASM)?;

        let (hp, max_hp) = (m.i32(data + 0x138)?, m.i32(data + 0x13C)?);
        let (stamina, max_stamina) = (m.i32(data + 0x154)?, m.i32(data + 0x158)?);
        let flags = m.u64(action_flags + 0x40)?;
        let dodging = flags & 0b10 != 0;
        // Raised together as an attack comes through: knockback and parryable.
        let striking = flags & (0b11 << 9) != 0;
        let (animation, animation_time) = current_animation(m, modules)?;
        let mount = mount_animation(m, modules);
        let arm_style = m.u32(asm + 0x08)?;
        let (left_slot, right_slot) = (m.u32(asm + 0x0C)?, m.u32(asm + 0x10)?);
        let sane = (1..100_000).contains(&max_hp)
            && (0..=max_hp).contains(&hp)
            && (1..10_000).contains(&max_stamina)
            && stamina <= max_stamina
            && arm_style <= 3
            && left_slot <= 2
            && right_slot <= 2;
        if !sane {
            return None;
        }

        let id = |slot: u32| m.i32(asm + 0x7C + 4 * u64::from(slot));
        let (left_id, right_id) = (id(left_slot * 2)?, id(right_slot * 2 + 1)?);
        if self.weapons.is_none() {
            let global = self.base + u64::from(self.globals.solo_params);
            match WeaponTable::load(m, global) {
                Ok(table) => self.weapons = Some(table),
                Err(e) => self.weapon_error = Some(e),
            }
        }
        self.weapon_ids = [left_id, right_id];
        if let Some(table) = &self.weapons {
            self.weapon_error = [left_id, right_id]
                .into_iter()
                .find(|&id| table.get(m, id).is_none())
                .map(|id| format!("weapon {id} is not among the {} known", table.rows.len()));
        }
        let held = |id| {
            self.weapons
                .as_ref()
                .and_then(|w| w.get(m, id))
                .unwrap_or(Held { weapon: Weapon::Melee, weight: 0.0 })
        };
        let (main, off) = match arm_style {
            2 => (held(left_id), None), // two-handing the left weapon
            3 => (held(right_id), None),
            _ => (held(right_id), Some(held(left_id))),
        };
        Some(Snapshot {
            hp, max_hp, stamina, max_stamina, dodging, striking, animation, animation_time, mount,
            main, off,
        })
    }
}

/// A character's latest animation and how many seconds into it they are.
fn current_animation(m: &impl Memory, modules: u64) -> Option<(i32, f32)> {
    let time_act = m.pointer(modules + 0x18)?;
    // The newest entry in a ring of ten.
    let newest = time_act + 0x20 + 16 * u64::from(m.u32(time_act + 0xC4)? % 10);
    Some((m.i32(newest)?, f32::from_le_bytes(m.bytes(newest + 4)?)))
}

/// The same for the player's mount. `None` when on foot, or when the game was
/// loaded while already riding, as it doesn't fill in the mount then.
fn mount_animation(m: &impl Memory, modules: u64) -> Option<(i32, f32)> {
    const RIDING: u32 = 5;
    let ride = m.pointer(modules + 0xE8)?;
    // The mount stays set after getting off, so check the state first.
    if m.u32(m.pointer(ride + 0x10)? + 0x50)? != RIDING {
        return None;
    }
    let mount = m.pointer(ride + 0x18)?;
    current_animation(m, m.pointer(mount + CHR_MODULES)?)
}

/// Where each row of EquipParamWeapon is.
struct WeaponTable {
    rows: Vec<(u32, u64)>,
}

impl WeaponTable {
    fn load(m: &impl Memory, global: u64) -> Result<Self, String> {
        let file = Self::locate(m, global).ok_or("weapon data not found")?;
        Self::parse(m, file).ok_or_else(|| {
            let head = m.bytes::<0x40>(file).map(|b| format!("{b:02x?}"));
            format!("weapon data has an unexpected layout: {}", head.unwrap_or_default())
        })
    }

    fn locate(m: &impl Memory, global: u64) -> Option<u64> {
        let repository = m.pointer(global)?;
        // Weapons are the first table: holder at 0x80, its first entry at +8.
        let entry = m.pointer(repository + 0x88)?;
        m.pointer(m.pointer(entry + 0x80)? + 0x80)
    }

    fn parse(m: &impl Memory, file: u64) -> Option<Self> {
        let name_at = m.u32(file + 0x10)?;
        let name = m.bytes::<22>(file + u64::from(name_at))?;
        let long_offsets = m.bytes::<1>(file + 0x2D)?[0] & 0x04 != 0;
        if &name != b"EQUIP_PARAM_WEAPON_ST\0" || !long_offsets {
            return None;
        }
        let count = u16::from_le_bytes(m.bytes(file + 0x0A)?);
        let mut table = vec![0; usize::from(count) * 24];
        if !m.read_into(file + 0x40, &mut table) {
            return None;
        }
        let mut rows: Vec<_> = table
            .as_chunks::<24>()
            .0
            .iter()
            .map(|r| {
                let id = u32::from_le_bytes(r[..4].try_into().unwrap());
                let offset = u64::from_le_bytes(r[8..16].try_into().unwrap());
                (id, file + offset)
            })
            .collect();
        rows.sort_unstable();
        Some(Self { rows })
    }

    fn get(&self, m: &impl Memory, id: i32) -> Option<Held> {
        // The last two digits are the upgrade level, which has no row.
        let id = u32::try_from(id).ok()? / 100 * 100;
        let row = self.rows[self.rows.binary_search_by_key(&id, |r| r.0).ok()?].1;
        Some(Held {
            weight: f32::from_le_bytes(m.bytes(row + 0x10)?),
            weapon: Weapon::from_type(u16::from_le_bytes(m.bytes(row + 0x1A6)?)),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[derive(Default)]
    struct Fake(HashMap<u64, u8>);

    impl Fake {
        fn put(&mut self, address: u64, bytes: &[u8]) {
            for (i, b) in bytes.iter().enumerate() {
                self.0.insert(address + i as u64, *b);
            }
        }
        fn ptr(&mut self, address: u64, to: u64) {
            self.put(address, &to.to_le_bytes());
        }
        fn int(&mut self, address: u64, value: i32) {
            self.put(address, &value.to_le_bytes());
        }
    }

    impl Memory for Fake {
        fn read_into(&self, address: u64, buffer: &mut [u8]) -> bool {
            buffer.iter_mut().enumerate().all(|(i, b)| {
                self.0.get(&(address + i as u64)).map(|v| *b = *v).is_some()
            })
        }
    }

    const GLOBALS: Globals = Globals { world_chr_man: 0x100, solo_params: 0x200 };

    /// A player with a +5 greatbow in the right hand and a shield in the left.
    fn world() -> Fake {
        let mut f = Fake::default();
        f.ptr(0x1100, 0x10_0000);
        f.ptr(0x10_0000 + 0x1E508, 0x20_0000);
        f.ptr(0x20_0000 + 0x190, 0x30_0000);
        f.ptr(0x30_0000, 0x31_0000);
        f.ptr(0x30_0008, 0x32_0000);
        f.ptr(0x20_0000 + 0x638, 0x40_0000);
        for (offset, v) in [(0x138, 900), (0x13C, 1000), (0x154, 80), (0x158, 100)] {
            f.int(0x31_0000 + offset, v);
        }
        f.put(0x32_0040, &0x402u64.to_le_bytes());
        f.ptr(0x30_0018, 0x33_0000);
        f.int(0x33_00C4, 3);
        f.int(0x33_0050, 40_030_000);
        f.put(0x33_0054, &0.5f32.to_le_bytes());
        for (offset, v) in [(0x08, 1), (0x0C, 0), (0x10, 1), (0x7C, 200_000), (0x7C + 12, 300_005)] {
            f.int(0x40_0000 + offset, v);
        }

        f.ptr(0x1200, 0x50_0000);
        f.ptr(0x50_0088, 0x51_0000);
        f.ptr(0x51_0080, 0x52_0000);
        f.ptr(0x52_0080, 0x60_0000);
        f.put(0x60_000A, &2u16.to_le_bytes());
        f.int(0x60_0010, 0x1000);
        f.put(0x60_002D, &[0x84]);
        f.put(0x60_1000, b"EQUIP_PARAM_WEAPON_ST\0");
        for (i, (id, wep_type, weight)) in [(200_000, 69u16, 15f32), (300_000, 53, 10.0)].iter().enumerate() {
            let (row, data) = (0x60_0040 + 24 * i as u64, 0x2000 + 0x298 * i as u64);
            f.put(row, &[0; 24]);
            f.int(row, *id);
            f.ptr(row + 8, data);
            f.put(0x60_0000 + data + 0x10, &weight.to_le_bytes());
            f.put(0x60_0000 + data + 0x1A6, &wep_type.to_le_bytes());
        }
        f
    }

    #[test]
    fn reads_player_and_weapons() {
        let got = Game::new(world(), 0x1000, GLOBALS).player().unwrap();
        let bow = Held { weapon: Weapon::Greatbow, weight: 10.0 };
        let shield = Held { weapon: Weapon::Shield, weight: 15.0 };
        assert_eq!(
            got,
            Snapshot {
                hp: 900, max_hp: 1000, stamina: 80, max_stamina: 100, dodging: true,
                striking: true, animation: 40_030_000, animation_time: 0.5, mount: None,
                main: bow, off: Some(shield),
            }
        );
        let mut f = world();
        f.int(0x40_0008, 2);
        let got = Game::new(f, 0x1000, GLOBALS).player().unwrap();
        assert_eq!((got.main, got.off), (shield, None));
    }

    #[test]
    fn reads_the_mount_only_while_riding() {
        let mount = |state| {
            let mut f = world();
            f.ptr(0x30_00E8, 0x70_0000);
            f.ptr(0x70_0010, 0x71_0000);
            f.int(0x71_0050, state);
            f.ptr(0x70_0018, 0x72_0000);
            f.ptr(0x72_0190, 0x73_0000);
            f.ptr(0x73_0018, 0x74_0000);
            f.int(0x74_00C4, 0);
            f.int(0x74_0020, 2200);
            f.put(0x74_0024, &0.25f32.to_le_bytes());
            Game::new(f, 0x1000, GLOBALS).player().unwrap().mount
        };
        assert_eq!(mount(5), Some((2200, 0.25)));
        assert_eq!(mount(0), None);
    }

    #[test]
    fn explains_failed_weapon_lookups() {
        let mut game = Game::new(world(), 0x1000, GLOBALS);
        game.player().unwrap();
        assert_eq!((game.weapon_ids, game.weapon_error), ([200_000, 300_005], None));

        let mut f = world();
        f.int(0x40_0000 + 0x7C + 12, 999_900);
        let mut game = Game::new(f, 0x1000, GLOBALS);
        game.player().unwrap();
        assert!(game.weapon_error.unwrap().contains("999900"));

        let mut f = world();
        f.put(0x60_1000, b"X");
        let mut game = Game::new(f, 0x1000, GLOBALS);
        game.player().unwrap();
        assert!(game.weapon_error.unwrap().contains("unexpected layout"));
    }

    #[test]
    fn loading_screens_and_nonsense_give_nothing() {
        let mut f = world();
        f.ptr(0x10_0000 + 0x1E508, 0);
        assert_eq!(Game::new(f, 0x1000, GLOBALS).player(), None);
        let mut f = world();
        f.int(0x40_0008, 77);
        assert_eq!(Game::new(f, 0x1000, GLOBALS).player(), None);
        assert_eq!(Game::new(Fake::default(), 0x1000, GLOBALS).player(), None);
    }

    /// Checks the signatures against a real executable:
    /// set ER_EXE to the path of eldenring.exe (2.2.0.0).
    #[test]
    fn signatures_match_real_game() {
        let Ok(path) = std::env::var("ER_EXE") else {
            eprintln!("skipped: ER_EXE not set");
            return;
        };
        let exe = std::fs::read(path).unwrap();
        let int = |at: usize| u32::from_le_bytes(exe[at..at + 4].try_into().unwrap());
        let mut file = Fake::default();
        file.put(0, &exe[..0x1000]);
        let (rva, _) = text_section(&file, 0).unwrap();
        // First section header: raw size at +16, file position at +20.
        let header = exe.windows(8).position(|w| w == b".text\0\0\0").unwrap();
        let (size, start) = (int(header + 16) as usize, int(header + 20) as usize);
        assert_eq!(
            Globals::find(&exe[start..start + size], rva),
            Some(Globals { world_chr_man: 0x3D6_5F88, solo_params: 0x3D8_1EE8 })
        );
    }
}
