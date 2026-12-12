//! A language which code can be highlighted in.

use std::path::Path;

use tree_sitter::Language as TreeSitterLanguage;

/// A language which code can be highlighted in.
///
/// Adding one is a variant here, the lines which name it in [`Language::of_name`],
/// [`Language::of_extension`] and [`Language::name`], and its grammar in [`Language::grammar`].
#[derive(Debug, Clone, Copy, Eq, PartialEq, Hash)]
pub enum Language {
    /// Bash, and close enough for other shells.
    Bash,
    /// C.
    C,
    /// Dockerfiles, and Containerfiles, which are the same.
    Dockerfile,
    /// Go.
    Go,
    /// JavaScript.
    JavaScript,
    /// JSON.
    Json,
    /// Markdown.
    Markdown,
    /// Python.
    Python,
    /// Rust.
    Rust,
    /// SQL.
    Sql,
    /// TOML.
    Toml,
    /// YAML.
    Yaml,
}

impl Language {
    /// Return the language which goes by a name, as a fenced code block in markdown gives it.
    pub fn of_name(name: &str) -> Option<Self> {
        // The name is whatever was typed, so it is matched without regard to case and the usual
        // short forms are allowed.
        return match name.trim().to_lowercase().as_str() {
            "bash" | "sh" | "shell" | "zsh" | "console" => Some(Self::Bash),
            "c" | "h" => Some(Self::C),
            "dockerfile" | "docker" | "containerfile" => Some(Self::Dockerfile),
            "go" | "golang" => Some(Self::Go),
            "javascript" | "js" | "jsx" | "node" => Some(Self::JavaScript),
            "json" | "jsonc" => Some(Self::Json),
            "markdown" | "md" => Some(Self::Markdown),
            "python" | "py" => Some(Self::Python),
            "rust" | "rs" => Some(Self::Rust),
            "sql" | "postgres" | "postgresql" | "psql" => Some(Self::Sql),
            "toml" => Some(Self::Toml),
            "yaml" | "yml" => Some(Self::Yaml),
            _ => None,
        };
    }

    /// Return the language which a file with the given extension is written in.
    ///
    /// This is here for showing a file rather than a chat, which is the other thing worth
    /// highlighting.
    pub fn of_extension(extension: &str) -> Option<Self> {
        return match extension.trim_start_matches('.').to_lowercase().as_str() {
            "bash" | "sh" | "zsh" => Some(Self::Bash),
            "c" | "h" => Some(Self::C),
            "dockerfile" | "containerfile" => Some(Self::Dockerfile),
            "go" => Some(Self::Go),
            "js" | "jsx" | "mjs" | "cjs" => Some(Self::JavaScript),
            "json" => Some(Self::Json),
            "md" | "markdown" => Some(Self::Markdown),
            "py" | "pyi" => Some(Self::Python),
            "rs" => Some(Self::Rust),
            "sql" => Some(Self::Sql),
            "toml" => Some(Self::Toml),
            "yaml" | "yml" => Some(Self::Yaml),
            _ => None,
        };
    }

    /// Return the language which the file at the path is written in.
    ///
    /// This is the same as [`Language::of_extension`], except for files known by their names
    /// rather than their extensions, such as `Dockerfile` and `Dockerfile.dev`.
    pub fn of_path(path: &Path) -> Option<Self> {
        let name: String = path.file_name()?.to_str()?.to_lowercase();
        let stem: &str = name.split('.').next().unwrap_or_default();
        if stem == "dockerfile" || stem == "containerfile" {
            return Some(Self::Dockerfile);
        }
        return Self::of_extension(path.extension()?.to_str()?);
    }

    /// Return what the language is called.
    pub fn name(&self) -> &'static str {
        return match self {
            Self::Bash => "bash",
            Self::C => "c",
            Self::Dockerfile => "dockerfile",
            Self::Go => "go",
            Self::JavaScript => "javascript",
            Self::Json => "json",
            Self::Markdown => "markdown",
            Self::Python => "python",
            Self::Rust => "rust",
            Self::Sql => "sql",
            Self::Toml => "toml",
            Self::Yaml => "yaml",
        };
    }

    /// Return the grammar for the language along with the query which picks out what each piece
    /// of code in it is.
    pub(crate) fn grammar(&self) -> (TreeSitterLanguage, &'static str) {
        return match self {
            Self::Bash => (
                tree_sitter_bash::LANGUAGE.into(),
                tree_sitter_bash::HIGHLIGHT_QUERY,
            ),
            Self::C => (
                tree_sitter_c::LANGUAGE.into(),
                tree_sitter_c::HIGHLIGHT_QUERY,
            ),
            Self::Dockerfile => (
                tree_sitter_containerfile::LANGUAGE.into(),
                tree_sitter_containerfile::HIGHLIGHTS_QUERY,
            ),
            Self::Go => (
                tree_sitter_go::LANGUAGE.into(),
                tree_sitter_go::HIGHLIGHTS_QUERY,
            ),
            Self::JavaScript => (
                tree_sitter_javascript::LANGUAGE.into(),
                tree_sitter_javascript::HIGHLIGHT_QUERY,
            ),
            Self::Json => (
                tree_sitter_json::LANGUAGE.into(),
                tree_sitter_json::HIGHLIGHTS_QUERY,
            ),
            // NOTE: The grammar's own query captures names which mean nothing here, so this has
            // its own.
            Self::Markdown => (
                tree_sitter_md::LANGUAGE.into(),
                include_str!("../queries/markdown.scm"),
            ),
            Self::Python => (
                tree_sitter_python::LANGUAGE.into(),
                tree_sitter_python::HIGHLIGHTS_QUERY,
            ),
            Self::Rust => (
                tree_sitter_rust::LANGUAGE.into(),
                tree_sitter_rust::HIGHLIGHTS_QUERY,
            ),
            Self::Sql => (
                tree_sitter_sequel::LANGUAGE.into(),
                tree_sitter_sequel::HIGHLIGHTS_QUERY,
            ),
            Self::Toml => (
                tree_sitter_toml_ng::LANGUAGE.into(),
                tree_sitter_toml_ng::HIGHLIGHTS_QUERY,
            ),
            Self::Yaml => (
                tree_sitter_yaml::LANGUAGE.into(),
                tree_sitter_yaml::HIGHLIGHTS_QUERY,
            ),
        };
    }
}
