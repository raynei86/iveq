//! What this computer can run. The engine itself reports the graphics devices, so
//! there is one answer for every maker, and it is the answer that counts.

use crate::catalog::Model;

#[derive(Debug, Clone, PartialEq)]
pub struct Gpu {
    pub name: String,
    pub mib: u64,
    /// Shares the computer's memory and is much slower than a separate card.
    pub shared: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Hardware {
    pub gpu: Option<Gpu>,
    pub memory_mib: u64,
}

/// Reads lines such as `  Vulkan0: NVIDIA GeForce RTX 3060 (12288 MiB, 11500 MiB free)`.
pub(crate) fn best_gpu(listing: &str) -> Option<Gpu> {
    let read = |line: &str| {
        let (_, rest) = line.strip_prefix("  ")?.split_once(": ")?;
        let (name, memory) = rest.rsplit_once(" (")?;
        let mib = memory.split_once(" MiB,")?.0.parse().ok()?;
        let low = name.to_lowercase();
        (!low.contains("llvmpipe") && mib > 0).then(|| Gpu { name: name.trim().into(), mib, shared: is_shared(&low) })
    };
    listing.lines().filter_map(read).max_by_key(|g| (!g.shared, g.mib))
}

fn is_shared(name: &str) -> bool {
    let intel = name.contains("intel") && !name.contains("arc");
    // AMD's built-in graphics carry no model number, or one ending in M such as 780M.
    let amd = name.contains("radeon")
        && (name.contains("vega")
            || name.contains("radeon graphics")
            || name.contains("radeon(tm) graphics")
            || name
                .split([' ', '(', ')'])
                .any(|w| w.len() == 4 && w.ends_with('m') && w[..3].bytes().all(|b| b.is_ascii_digit())));
    intel || amd
}

impl Hardware {
    pub fn runs(&self, m: &Model) -> bool {
        self.runs_size(m.needs_mib, m.light)
    }

    pub fn runs_size(&self, needs_mib: u64, light: bool) -> bool {
        let on_card = self.gpu.as_ref().is_some_and(|g| !g.shared && needs_mib <= g.mib);
        // Leaves the other half for the system and other programs.
        on_card || light && needs_mib <= self.memory_mib / 2
    }

    /// The most capable model that runs well. `models` goes from small to large.
    pub fn choose<'a>(&self, models: &'a [Model]) -> Option<&'a Model> {
        let on_card = |m: &&Model| self.gpu.as_ref().is_some_and(|g| !g.shared && m.needs_mib <= g.mib);
        models.iter().rev().find(on_card).or_else(|| models.iter().rev().find(|m| self.runs(m)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::Catalog;

    fn pick(listing: &str, memory_gib: u64) -> Option<String> {
        let h = Hardware { gpu: best_gpu(listing), memory_mib: memory_gib * 1024 };
        h.choose(&Catalog::official().models).map(|m| m.id.clone())
    }

    #[test]
    fn the_strongest_graphics_card_is_found() {
        let list = "Available devices:\n  Vulkan0: AMD Radeon(TM) Graphics (16000 MiB, 15000 MiB free)\n  Vulkan1: NVIDIA GeForce RTX 4060 Laptop GPU (8188 MiB, 7300 MiB free)\n";
        let g = best_gpu(list).unwrap();
        assert_eq!((g.name.as_str(), g.mib, g.shared), ("NVIDIA GeForce RTX 4060 Laptop GPU", 8188, false));
        assert_eq!(best_gpu("Available devices:\n  (none)\n"), None);
        assert_eq!(best_gpu("  Vulkan0: llvmpipe (LLVM 21.1, 256 bits) (12000 MiB, 9000 MiB free)"), None);
        for (name, shared) in [
            ("AMD Radeon 780M Graphics (RADV PHOENIX)", true),
            ("AMD Radeon RX 7800 XT", false),
            ("AMD Radeon RX 7600M XT", false),
            ("Intel(R) Iris(R) Xe Graphics", true),
            ("Intel(R) Arc(TM) B580 Graphics", false),
            ("Apple M3 Pro", false),
        ] {
            let g = best_gpu(&format!("  D0: {name} (8000 MiB, 8000 MiB free)")).unwrap();
            assert_eq!((g.name.as_str(), g.shared), (name, shared));
        }
    }

    #[test]
    fn a_real_listing_from_b13633_is_understood() {
        let list = "Available devices:\n  Vulkan0: AMD Radeon Graphics (RADV RENOIR) (9507 MiB, 7871 MiB free)\n";
        let gpu = best_gpu(list).unwrap();
        assert_eq!((gpu.name.as_str(), gpu.mib, gpu.shared), ("AMD Radeon Graphics (RADV RENOIR)", 9507, true));
        // Built-in graphics report plenty of memory, but it is the computer's own.
        let h = Hardware { gpu: Some(gpu), memory_mib: 12_870 };
        assert_eq!(h.choose(&Catalog::official().models).unwrap().id, "gemma-4-e2b");
    }

    #[test]
    fn the_model_matches_the_computer() {
        let card = |mib: u64| format!("  Vulkan0: NVIDIA GeForce (  {mib} MiB, 1 MiB free)").replace("(  ", "(");
        assert_eq!(pick(&card(24564), 32).as_deref(), Some("gemma-4-26b"));
        assert_eq!(pick(&card(16376), 32).as_deref(), Some("gemma-4-12b"));
        assert_eq!(pick(&card(12288), 16).as_deref(), Some("gemma-4-12b"));
        assert_eq!(pick(&card(8188), 16).as_deref(), Some("gemma-4-e4b"));
        assert_eq!(pick(&card(4096), 16).as_deref(), Some("gemma-4-e2b"));
        assert_eq!(pick("  (none)", 16).as_deref(), Some("gemma-4-e4b"));
        assert_eq!(pick("  (none)", 8).as_deref(), Some("gemma-4-e2b"));
        assert_eq!(pick("  (none)", 4), None);
        assert_eq!(
            pick("  Vulkan0: Intel(R) UHD Graphics (16000 MiB, 1 MiB free)", 64).as_deref(),
            Some("gemma-4-e4b")
        );
    }
}
