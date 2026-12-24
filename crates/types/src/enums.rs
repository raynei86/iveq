use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Defines an enum whose wire form is the exact string stored in SQLite.
macro_rules! text_enum {
    ($(#[$m:meta])* $name:ident { $($var:ident = $s:literal),+ $(,)? }) => {
        $(#[$m])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
        #[ts(export)]
        pub enum $name { $(#[serde(rename = $s)] $var),+ }
        impl $name {
            pub const ALL: &'static [Self] = &[$(Self::$var),+];
            pub fn as_str(self) -> &'static str { match self { $(Self::$var => $s),+ } }
        }
        impl std::str::FromStr for $name {
            type Err = String;
            fn from_str(s: &str) -> Result<Self, String> {
                match s { $($s => Ok(Self::$var),)+ _ => Err(format!("unknown {}: {s}", stringify!($name))) }
            }
        }
    };
}

text_enum!(SourceLang { Ja = "ja", Zh = "zh", Ko = "ko" });
text_enum!(TargetLang { En = "en", ZhHans = "zh-Hans" });
text_enum!(ChineseQuotes { Corner = "corner", Curly = "curly" });
text_enum!(SourceFormat { Epub = "epub", Html = "html", Txt = "txt" });
text_enum!(
    /// Why a book on the shelf cannot be opened. `Unreadable` may pass, such as a file in use.
    ShelfProblem { Missing = "missing", Damaged = "damaged", TooNew = "too_new", Unreadable = "unreadable" }
);
text_enum!(ViewMode { Reader = "reader", Editor = "editor" });
text_enum!(ChunkStatus {
    Pending = "pending", Translating = "translating", Translated = "translated",
    QaFailedDeterministic = "qa_failed_deterministic", QaFlaggedLlm = "qa_flagged_llm",
    Approved = "approved",
});
text_enum!(CriticState {
    NotRun = "not_run", Passed = "passed", Flagged = "flagged", Error = "error", Skipped = "skipped",
});
text_enum!(ApprovedVia { Reviewed = "reviewed", Bulk = "bulk", ReaderAccepted = "reader_accepted" });
text_enum!(ParagraphKind {
    Body = "body", Heading = "heading", ListItem = "list_item", TableCell = "table_cell",
    Caption = "caption", Footnote = "footnote", TocLabel = "toc_label", AltText = "alt_text",
    Metadata = "metadata",
});
text_enum!(
    /// Why a chapter is not translated. `Chosen` is a person's decision; iveq finds the others.
    LeftOut {
        TitlePage = "title_page", Contents = "contents", Copyright = "copyright", Credits = "credits",
        Author = "author", Chosen = "chosen",
    }
);
text_enum!(TextOrigin {
    Llm = "llm", Human = "human", Suggestion = "suggestion", Memory = "memory", Rename = "rename",
});
text_enum!(LoreType {
    Character = "character", Location = "location", Organization = "organization",
    Item = "item", Term = "term", StyleRule = "style_rule",
});
text_enum!(LoreStatus { PendingReview = "pending_review", Approved = "approved", Rejected = "rejected" });
text_enum!(LoreOrigin { Human = "human", Prescan = "prescan", Extract = "extract", Import = "import" });
text_enum!(MatchMode { Auto = "auto", Exact = "exact", Word = "word", Always = "always" });
text_enum!(Severity { Minor = "minor", Major = "major" });
text_enum!(IssueCategory {
    UnnaturalDialogue = "unnatural_dialogue", Cadence = "cadence",
    GlossaryViolation = "glossary_violation", ToneDrift = "tone_drift",
    Mistranslation = "mistranslation", Omission = "omission",
});
text_enum!(IssueResolution {
    Open = "open", Accepted = "accepted", Dismissed = "dismissed", Superseded = "superseded",
});
text_enum!(CommentState { Open = "open", Applied = "applied", Resolved = "resolved" });
text_enum!(NoteCategory {
    WrongName = "wrong_name", WrongSpeaker = "wrong_speaker", Confusing = "confusing",
    TooStiff = "too_stiff", Other = "other",
});
text_enum!(QuestionKind {
    Pronouns = "pronouns", Spelling = "spelling", TermChoice = "term_choice",
    SpeechStyle = "speech_style",
});
text_enum!(QuestionState { Open = "open", Answered = "answered", Dismissed = "dismissed" });
text_enum!(SummaryKind { ChapterDigest = "chapter_digest", StorySoFar = "story_so_far" });
text_enum!(JobKind {
    Prescan = "prescan", Translate = "translate", Retry = "retry", Extract = "extract",
    Qa = "qa", Export = "export",
});
text_enum!(JobState {
    Queued = "queued", Running = "running", Paused = "paused", Interrupted = "interrupted",
    Succeeded = "succeeded", Failed = "failed", Cancelled = "cancelled",
});
text_enum!(Stage { Translator = "translator", Extractor = "extractor", Critic = "critic" });
text_enum!(ProviderKind {
    Opencode = "opencode", OpencodeGo = "opencode_go",
    Deepseek = "deepseek", OpenaiCompatible = "openai_compatible", Ollama = "ollama",
    Local = "local",
    HostedProxy = "hosted_proxy",
});
text_enum!(LocalStep {
    Engine = "engine", Model = "model", Starting = "starting", Ready = "ready",
    Stopped = "stopped", Failed = "failed",
});
text_enum!(KeyStorage { OsStore = "os_store", Session = "session", EncryptedFile = "encrypted_file" });
text_enum!(StructuredOutput {
    JsonSchema = "json_schema", StrictTool = "strict_tool", JsonMode = "json_mode",
    PlainText = "plain_text",
});
text_enum!(ErrorCode {
    NotFound = "not_found", InvalidInput = "invalid_input", RevisionConflict = "revision_conflict",
    ParagraphLocked = "paragraph_locked", TokensInvalid = "tokens_invalid",
    IllegalTransition = "illegal_transition", JobActive = "job_active", BudgetReached = "budget_reached",
    DrmProtected = "drm_protected", UnsafeArchive = "unsafe_archive", UnsupportedFile = "unsupported_file",
    ProjectTooNew = "project_too_new", KeyMissing = "key_missing", KeyInvalid = "key_invalid",
    KeyStoreUnavailable = "key_store_unavailable", NoCredit = "no_credit", RateLimited = "rate_limited",
    ProviderUnreachable = "provider_unreachable", ProviderRefusal = "provider_refusal",
    ContextTruncated = "context_truncated", ExportBlocked = "export_blocked", Storage = "storage",
    DiskFull = "disk_full", Internal = "internal",
});

impl NoteCategory {
    /// How a complaint is put to the model, before the person's own words.
    pub fn instruction(self) -> &'static str {
        match self {
            Self::WrongName => "A name is wrong here.",
            Self::WrongSpeaker => "The reader thinks the wrong person speaks or acts here. Check who does what.",
            Self::Confusing => "The reader finds this confusing. Make the meaning clear without adding anything.",
            Self::TooStiff => "The reader finds this stiff. Make it sound like natural modern fiction.",
            Self::Other => "",
        }
    }
}

impl ChunkStatus {
    /// The state machine in design section 2.4. Anything not listed is a bug.
    pub fn can_become(self, next: Self) -> bool {
        use ChunkStatus::*;
        matches!(
            (self, next),
            (Pending, Translating)
                // pause, cancel and crash recovery
                | (Translating, Pending | Translated | QaFailedDeterministic)
                | (Translated, QaFlaggedLlm | Approved | Pending)
                | (QaFlaggedLlm, Translated | Approved | Pending)
                // a human fixed the text and it passed the checks, or a retry
                | (QaFailedDeterministic, Translated | Pending | Translating)
                // edited, un-approved, or sent back with comments
                | (Approved, Translated | Pending)
        )
    }
}

impl ChineseQuotes {
    /// Novels from Japan usually keep corner brackets in Chinese.
    pub fn usual(source: SourceLang) -> Self {
        if source == SourceLang::Ja { Self::Corner } else { Self::Curly }
    }
}

impl TargetLang {
    /// Chinese into Chinese is no translation.
    pub fn suits(self, source: SourceLang) -> bool {
        self != Self::ZhHans || source != SourceLang::Zh
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::En => "English",
            Self::ZhHans => "Chinese",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failed_or_untranslated_text_can_never_be_approved_directly() {
        for s in [ChunkStatus::Pending, ChunkStatus::Translating, ChunkStatus::QaFailedDeterministic] {
            assert!(!s.can_become(ChunkStatus::Approved), "{s:?}");
        }
    }

    #[test]
    fn wire_and_text_forms_agree() {
        for s in ChunkStatus::ALL {
            assert_eq!(serde_json::to_value(s).unwrap(), s.as_str());
            assert_eq!(s.as_str().parse::<ChunkStatus>().unwrap(), *s);
        }
    }
}
