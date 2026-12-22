//! What iveq may download. Every file is pinned by address, size and checksum, so
//! nothing changes under us and a tampered file is refused.

#[derive(Debug, Clone)]
pub struct Download {
    pub url: String,
    pub sha256: String,
    pub size: u64,
}

#[derive(Debug, Clone)]
pub struct Model {
    pub id: String,
    pub name: String,
    pub about: String,
    pub file: Download,
    /// Graphics memory for the model, 16k tokens of context and working space.
    pub needs_mib: u64,
    /// Bearable without a separate graphics card.
    pub light: bool,
}

#[derive(Debug, Clone)]
pub struct Catalog {
    pub engine_version: String,
    /// `None` where no engine is published for this kind of computer.
    pub engine: Option<Download>,
    /// Smallest first.
    pub models: Vec<Model>,
}

/// llama.cpp, MIT. The Vulkan builds run on NVIDIA, AMD and Intel graphics.
const ENGINE: &str = "b13633";

impl Catalog {
    pub fn official() -> Self {
        let engine = |file: &str, size, sha: &str| {
            Some(Download {
                url: format!(
                    "https://github.com/ggml-org/llama.cpp/releases/download/{ENGINE}/llama-{ENGINE}-bin-{file}"
                ),
                sha256: sha.into(),
                size,
            })
        };
        let engine = match (std::env::consts::OS, std::env::consts::ARCH) {
            ("windows", "x86_64") => engine(
                "win-vulkan-x64.zip",
                31_147_554,
                "f6ce1b9f69592c7b8e172fc2fd4538ab7df3b3922b87c2a76699fd41f27ae5dc",
            ),
            ("windows", "aarch64") => engine(
                "win-vulkan-arm64.zip",
                20_296_956,
                "846f92fdef4ca0dcfe4424ec7eb9768ae86bed62c828ad5d54a6249ff15d8983",
            ),
            ("macos", "aarch64") => engine(
                "macos-arm64.tar.gz",
                17_904_672,
                "cc0d8c4599756a498355636d5ec1b7dc1f8bb456d439ae4fca971c197faf325e",
            ),
            ("linux", "x86_64") => engine(
                "ubuntu-vulkan-x64.tar.gz",
                29_482_495,
                "028785585f9eb98dbe6c2c2347e9d95c3b4e75e68d627635f74823b207416d98",
            ),
            ("linux", "aarch64") => engine(
                "ubuntu-vulkan-arm64.tar.gz",
                24_914_438,
                "d6e2196633ca8f271adc7a74b819284a28d10012c918ba8f85bba4a472b9daa0",
            ),
            _ => None,
        };
        // Google's own Gemma 4 files, Apache 2.0. Its small versions keep the quality of
        // larger number formats, which matters for Japanese, Chinese and Korean.
        let model = |id: &str, name: &str, about: &str, path: &str, size, sha: &str, needs_mib, light| Model {
            id: id.into(),
            name: name.into(),
            about: about.into(),
            file: Download { url: format!("https://huggingface.co/{path}"), sha256: sha.into(), size },
            needs_mib,
            light,
        };
        Self {
            engine_version: ENGINE.into(),
            engine,
            models: vec![
                model(
                    "gemma-4-e2b",
                    "Gemma 4 Mini",
                    "For lighter computers. You can follow the story, but expect wrong details and missing sentences.",
                    "unsloth/gemma-4-E2B-it-GGUF/resolve/0314792d7f1f7e229411f620751375812bb9faf2/gemma-4-E2B-it-Q4_K_M.gguf",
                    3_106_738_272,
                    "740185b21d22ceb83a11c3aa62ad5842ef32c70f6096d756bbee85a1e4ec34b8",
                    3_900,
                    true,
                ),
                model(
                    "gemma-4-e4b",
                    "Gemma 4 Small",
                    "Understandable, with some mistakes.",
                    "google/gemma-4-E4B-it-qat-q4_0-gguf/resolve/4b4a2c1d584be7264f87aac328a1bc739ce81b6c/gemma-4-E4B_q4_0-it.gguf",
                    5_154_941_280,
                    "676c35070db6dbe52f93e9c864ee0fba4eddea94b9c875d9cb10daff453fbaee",
                    6_600,
                    true,
                ),
                model(
                    "gemma-4-12b",
                    "Gemma 4 Medium",
                    "A good balance of quality and speed.",
                    "google/gemma-4-12B-it-qat-q4_0-gguf/resolve/29d097773436b69ff9feafd636ab4cf873786537/gemma-4-12b-it-qat-q4_0.gguf",
                    6_975_879_296,
                    "93567e57a8fe10b23569b9d9ec38cd005deedf71e29477c421a4b83f418a538b",
                    9_500,
                    false,
                ),
                model(
                    "gemma-4-26b",
                    "Gemma 4 Large",
                    "The best quality here. Needs a powerful graphics card.",
                    "google/gemma-4-26B-A4B-it-qat-q4_0-gguf/resolve/d1c082be9cf3c8a514acf63b8761f4b41935842e/gemma-4-26B_q4_0-it.gguf",
                    14_439_363_584,
                    "3eca3b8f6d7baf218a7dd6bba5fb59a56ee25fe2d567b6f5f589b4f697eca51d",
                    17_500,
                    false,
                ),
            ],
        }
    }
}
