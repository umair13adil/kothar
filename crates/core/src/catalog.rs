//! The models Kothar offers to download, and which one suits a computer.
//!
//! Every file is pinned to one version and one SHA-256, so a download is
//! exactly the file that was checked. `ram_gb` is an estimate for a long
//! thread (32K tokens).

#[derive(Clone, Copy, Debug, serde::Serialize)]
pub struct Entry {
    pub id: &'static str,
    pub name: &'static str,
    pub note: &'static str,
    #[serde(skip)]
    pub repo: &'static str,
    #[serde(skip)]
    pub revision: &'static str,
    #[serde(skip)]
    pub file: &'static str,
    pub bytes: u64,
    #[serde(skip)]
    pub sha256: &'static str,
    pub ram_gb: f64,
    /// Whether it can work in a folder, and not only chat.
    pub tools: bool,
}

/// The most capable first. [`best`] relies on this order.
pub const MODELS: &[Entry] = &[
    Entry {
        id: "qwen3.8-27b",
        name: "Qwen3.8-27B",
        note: "The most capable. Needs 32 GB of memory",
        repo: "unsloth/Qwen3.8-27B-GGUF",
        revision: "4af51b3542f775b0a8e4b310bfb3f17e01c306c9",
        file: "Qwen3.8-27B-UD-Q4_K_M.gguf",
        bytes: 16_564_259_744,
        sha256: "1bce504dfecd84153666928a41d8a66706f0158d3a317bc5196b72819d7dc529",
        ram_gb: 19.0,
        tools: true,
    },
    Entry {
        id: "gemma-4-12b",
        name: "Gemma 4 12B",
        note: "Strong at files and code",
        repo: "unsloth/gemma-4-12b-it-GGUF",
        revision: "fc034cfff751157913579611efad8462ac1be606",
        file: "gemma-4-12b-it-Q4_K_M.gguf",
        bytes: 7_121_861_440,
        sha256: "0a270ec9fe6b34f4a0d33992b6135117b484ebc4766ab76b51d4ae8c457e4c42",
        ram_gb: 8.6,
        tools: true,
    },
    Entry {
        id: "qwen3.5-9b",
        name: "Qwen3.5-9B",
        note: "Smaller, leaves more memory free",
        repo: "unsloth/Qwen3.5-9B-GGUF",
        revision: "3885219b6810b007914f3a7950a8d1b469d598a5",
        file: "Qwen3.5-9B-Q4_K_M.gguf",
        bytes: 5_680_522_464,
        sha256: "03b74727a860a56338e042c4420bb3f04b2fec5734175f4cb9fa853daf52b7e8",
        ram_gb: 7.3,
        tools: true,
    },
    Entry {
        id: "gemma-4-e4b",
        name: "Gemma 4 E4B",
        note: "Leaves room for other apps",
        repo: "google/gemma-4-E4B-it-qat-q4_0-gguf",
        revision: "4b4a2c1d584be7264f87aac328a1bc739ce81b6c",
        file: "gemma-4-E4B_q4_0-it.gguf",
        bytes: 5_154_941_280,
        sha256: "676c35070db6dbe52f93e9c864ee0fba4eddea94b9c875d9cb10daff453fbaee",
        ram_gb: 6.3,
        tools: true,
    },
    Entry {
        id: "spark-x2.6-4b",
        name: "Spark-X2.6 4B",
        note: "The lightest. English and Chinese",
        repo: "XHToken/Spark-X2.6-4B-GGUF",
        revision: "0a9d1b456a1d36262a7f2bf2196ca9458ce5b314",
        file: "Spark-X2.6-4B-Q4_K_M.gguf",
        bytes: 3_543_441_312,
        sha256: "91cb2811aebb47ac916aa619d27d4cdd7f4143106b7917accb8ead4cd7f5cbd9",
        ram_gb: 5.3,
        tools: true,
    },
    Entry {
        id: "deepseek-r1-7b",
        name: "DeepSeek R1 Distill 7B",
        note: "Chat only. Can't work in folders",
        repo: "bartowski/DeepSeek-R1-Distill-Qwen-7B-GGUF",
        revision: "361004151d4f4f6b446dc5e6d46fbf4422a80d5f",
        file: "DeepSeek-R1-Distill-Qwen-7B-Q4_K_M.gguf",
        bytes: 4_683_073_504,
        sha256: "731ece8d06dc7eda6f6572997feb9ee1258db0784827e642909d9b565641937b",
        ram_gb: 7.1,
        tools: false,
    },
    Entry {
        id: "qwen3-8b",
        name: "Qwen3-8B",
        note: "Older. Qwen3.5-9B needs less memory",
        repo: "Qwen/Qwen3-8B-GGUF",
        revision: "7c41481f57cb95916b40956ab2f0b139b296d974",
        file: "Qwen3-8B-Q4_K_M.gguf",
        bytes: 5_027_783_488,
        sha256: "d98cdcbd03e17ce47681435b5150e34c1417f50b5c0019dd560e4882c5745785",
        ram_gb: 10.4,
        tools: true,
    },
];

impl Entry {
    pub fn url(&self) -> String {
        format!("https://huggingface.co/{}/resolve/{}/{}", self.repo, self.revision, self.file)
    }
}

pub fn find(id: &str) -> Option<&'static Entry> {
    MODELS.iter().find(|m| m.id == id)
}

/// How much of the computer's memory a model may use. The rest is for the
/// system and other apps, and a Mac's graphics part cannot use all of it.
pub fn budget_gb(memory_gb: f64) -> f64 {
    memory_gb * 0.7
}

/// The recommended model, and a smaller one if there is one.
pub fn best(memory_gb: f64) -> (Option<&'static Entry>, Option<&'static Entry>) {
    const OFFERED: usize = 5; // The first five. The others are there on request.
    let mut fits = MODELS[..OFFERED].iter().filter(|m| m.ram_gb <= budget_gb(memory_gb));
    (fits.next(), fits.next())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recommends_what_fits() {
        let pick = |gb| {
            let (a, b) = best(gb);
            (a.map(|m| m.id), b.map(|m| m.id))
        };
        assert_eq!(pick(4.0), (None, None));
        assert_eq!(pick(8.0), (Some("spark-x2.6-4b"), None));
        assert_eq!(pick(16.0), (Some("gemma-4-12b"), Some("qwen3.5-9b")));
        assert_eq!(pick(24.0), (Some("gemma-4-12b"), Some("qwen3.5-9b")));
        assert_eq!(pick(32.0), (Some("qwen3.8-27b"), Some("gemma-4-12b")));
    }
}
