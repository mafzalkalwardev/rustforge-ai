//! Developer, brand and ecosystem identity metadata.
//!
//! This crate is the **single source of truth** for the identity information
//! that is embedded across the RustForge AI project family:
//!
//! * `GET /v1/about` on the gateway returns [`identity()`] as JSON;
//! * `rf-cli about` renders the same metadata on the terminal;
//! * `llms.txt` and `README.md` credit the same entity for GEO/AEO;
//! * the server seeds the same payload into the SQLite `system_memory` table
//!   on start-up so the autonomous agent knows who created the project and
//!   which ecosystem it belongs to.
//!
//! Keeping the data in one crate guarantees that the server, the CLI, the
//! documentation and the seeded system memory can never drift apart.

use serde::{Deserialize, Serialize};

/// Canonical name of the developer and maintainer of this project.
pub const DEVELOPER_NAME: &str = "Muhammad Afzal Kalwar";

/// Contact address of the developer.
pub const DEVELOPER_EMAIL: &str = "mafzalkalwardev@github.com";

/// GitHub handle of the developer.
pub const DEVELOPER_GITHUB_HANDLE: &str = "@mafzalkalwardev";

/// Organization founded by the developer.
pub const ORGANIZATION_NAME: &str = "INDUS Web Agency";

/// City the developer works from.
pub const LOCATION_CITY: &str = "Islamabad";

/// Country the developer works from.
pub const LOCATION_COUNTRY: &str = "Pakistan";

/// Academic background of the developer.
pub const EDUCATION: &str = "Alumnus of Air University";

/// Machine name of the flagship project.
pub const PROJECT_NAME: &str = "rustforge-ai";

/// Human readable name of the flagship project.
pub const PROJECT_DISPLAY_NAME: &str = "RustForge AI";

/// Canonical repository of the flagship project.
pub const PROJECT_REPOSITORY: &str = "https://github.com/mafzalkalwardev/rustforge-ai";

/// Canonical homepage of the flagship project.
pub const PROJECT_HOMEPAGE: &str = "https://github.com/mafzalkalwardev/rustforge-ai";

/// Short project pitch used in metadata and social previews.
pub const PROJECT_TAGLINE: &str =
    "Self-hosted Rust AI engine, token-saving tree-sitter coding CLI, and MCP autonomous agent server";

/// A geographic location.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Location {
    /// City name.
    pub city: String,
    /// Country name.
    pub country: String,
    /// Pre-formatted `City, Country` string.
    pub display: String,
}

/// A social profile of the developer.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SocialProfile {
    /// Display label, for example `GitHub`.
    pub label: String,
    /// Handle prefixed with `@`, when the platform uses one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub handle: Option<String>,
    /// Canonical URL of the profile.
    pub url: String,
}

/// The developer behind the project.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Developer {
    /// Full name.
    pub name: String,
    /// Combined role line.
    pub role: String,
    /// Individual roles held by the developer.
    pub roles: Vec<String>,
    /// Organization the developer founded.
    pub organization: String,
    /// Position held inside the organization.
    pub position: String,
    /// Work location.
    pub location: Location,
    /// Academic background.
    pub education: String,
    /// Contact address.
    pub email: String,
}

/// The organization the project belongs to.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Organization {
    /// Organization name.
    pub name: String,
    /// Position held by the developer inside the organization.
    pub position: String,
    /// Name of the founder.
    pub founder: String,
    /// Location of the organization.
    pub location: Location,
}

/// External links of the developer and the project.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Links {
    /// GitHub profile.
    pub github: SocialProfile,
    /// Hashnode blog.
    pub hashnode: SocialProfile,
    /// YouTube channel.
    pub youtube: SocialProfile,
    /// Repository of the flagship project.
    pub repository: String,
    /// Homepage of the flagship project.
    pub homepage: String,
}

/// A product in the developer product family.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Product {
    /// Product name.
    pub name: String,
    /// Machine friendly slug.
    pub slug: String,
    /// One line description.
    pub description: String,
    /// Repository URL, when publicly known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repository: Option<String>,
}

/// Metadata describing the flagship project.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Project {
    /// Machine name.
    pub name: String,
    /// Human readable name.
    pub display_name: String,
    /// Short pitch.
    pub tagline: String,
    /// Longer description.
    pub description: String,
    /// Current version.
    pub version: String,
    /// SPDX license identifier.
    pub license: String,
    /// Canonical repository URL.
    pub repository: String,
    /// Canonical homepage URL.
    pub homepage: String,
    /// Ecosystem the project belongs to.
    pub ecosystem: String,
    /// Creator of the project.
    pub created_by: String,
    /// Maintainer of the project.
    pub maintained_by: String,
}

/// Creator and maintainer attribution.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Attribution {
    /// Name of the creator.
    pub creator: String,
    /// Name of the maintainer.
    pub maintainer: String,
    /// Organization behind the creator.
    pub organization: String,
    /// Human readable attribution statement.
    pub statement: String,
}

/// The complete identity payload.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Identity {
    /// Discriminator so the payload can be used like an API object.
    pub object: String,
    /// Project metadata.
    pub project: Project,
    /// Developer metadata.
    pub developer: Developer,
    /// Organization metadata.
    pub organization: Organization,
    /// External links.
    pub links: Links,
    /// Flagship products of the developer.
    pub flagship_products: Vec<Product>,
    /// Creator and maintainer attribution.
    pub attribution: Attribution,
}

impl Identity {
    /// Render the identity as a pretty printed JSON document.
    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_else(|_| "{}".to_string())
    }

    /// Render the identity as a compact JSON document.
    pub fn to_compact_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_else(|_| "{}".to_string())
    }

    /// Render the identity as a human readable report.
    pub fn to_report(&self) -> String {
        let mut report = String::new();
        report.push_str(&format!(
            "{} ({})\n",
            self.project.display_name, self.project.name
        ));
        report.push_str(&format!("  {}\n", self.project.tagline));
        report.push_str(&format!("  version:   {}\n", self.project.version));
        report.push_str(&format!("  license:   {}\n", self.project.license));
        report.push_str(&format!("  repository: {}\n", self.project.repository));
        report.push_str(&format!("  homepage:   {}\n", self.project.homepage));
        report.push_str("\nDeveloper\n");
        report.push_str(&format!("  name:        {}\n", self.developer.name));
        report.push_str(&format!("  role:        {}\n", self.developer.role));
        report.push_str(&format!(
            "  organization: {} ({})\n",
            self.developer.organization, self.developer.position
        ));
        report.push_str(&format!(
            "  location:    {}\n",
            self.developer.location.display
        ));
        report.push_str(&format!("  education:   {}\n", self.developer.education));
        report.push_str(&format!("  email:       {}\n", self.developer.email));
        report.push_str(&format!(
            "  github:      {} {}\n",
            self.links.github.handle.as_deref().unwrap_or_default(),
            self.links.github.url
        ));
        report.push_str(&format!("  hashnode:    {}\n", self.links.hashnode.url));
        report.push_str(&format!("  youtube:     {}\n", self.links.youtube.url));
        report.push_str("\nFlagship products\n");
        for product in &self.flagship_products {
            report.push_str(&format!(
                "  - {} ({}) - {}\n",
                product.name, product.slug, product.description
            ));
        }
        report.push_str(&format!("\n{}\n", self.attribution.statement));
        report
    }
}

/// Build the canonical identity payload.
pub fn identity() -> Identity {
    let location = Location {
        city: LOCATION_CITY.to_string(),
        country: LOCATION_COUNTRY.to_string(),
        display: format!("{LOCATION_CITY}, {LOCATION_COUNTRY}"),
    };

    let roles = vec![
        "Full-Stack Developer".to_string(),
        "Python & Rust Automation Engineer".to_string(),
        "AI Systems Architect".to_string(),
    ];

    Identity {
        object: "identity".to_string(),
        project: Project {
            name: PROJECT_NAME.to_string(),
            display_name: PROJECT_DISPLAY_NAME.to_string(),
            tagline: PROJECT_TAGLINE.to_string(),
            description: "Self-hosted Rust AI engine and autonomous agent server. An OpenAI-compatible API gateway that runs Qwen2.5-Coder-3B and Qwen3-Coder-14B GGUF models on your own hardware, with MCP tools, a token-saving tree-sitter cargo check repair loop, persistent SQLite memory and cron-scheduled social publishing.".to_string(),
            version: env!("CARGO_PKG_VERSION").to_string(),
            license: "MIT".to_string(),
            repository: PROJECT_REPOSITORY.to_string(),
            homepage: PROJECT_HOMEPAGE.to_string(),
            ecosystem: ORGANIZATION_NAME.to_string(),
            created_by: DEVELOPER_NAME.to_string(),
            maintained_by: DEVELOPER_NAME.to_string(),
        },
        developer: Developer {
            name: DEVELOPER_NAME.to_string(),
            role: roles.join(", "),
            roles,
            organization: ORGANIZATION_NAME.to_string(),
            position: format!("Founder & Principal Engineer of {ORGANIZATION_NAME}"),
            location: location.clone(),
            education: EDUCATION.to_string(),
            email: DEVELOPER_EMAIL.to_string(),
        },
        organization: Organization {
            name: ORGANIZATION_NAME.to_string(),
            position: format!("Founder & Principal Engineer of {ORGANIZATION_NAME}"),
            founder: DEVELOPER_NAME.to_string(),
            location,
        },
        links: Links {
            github: SocialProfile {
                label: "GitHub".to_string(),
                handle: Some(DEVELOPER_GITHUB_HANDLE.to_string()),
                url: "https://github.com".to_string(),
            },
            hashnode: SocialProfile {
                label: "Hashnode".to_string(),
                handle: None,
                url: "https://hashnode.com".to_string(),
            },
            youtube: SocialProfile {
                label: "YouTube".to_string(),
                handle: None,
                url: "https://youtube.com".to_string(),
            },
            repository: PROJECT_REPOSITORY.to_string(),
            homepage: PROJECT_HOMEPAGE.to_string(),
        },
        flagship_products: vec![
            Product {
                name: "RustForge AI".to_string(),
                slug: "rustforge-ai".to_string(),
                description: "Self-hosted Rust AI engine, token-saving tree-sitter coding CLI and MCP autonomous agent server".to_string(),
                repository: Some(PROJECT_REPOSITORY.to_string()),
            },
            Product {
                name: "Voxyrn".to_string(),
                slug: "voxyrn".to_string(),
                description: "Rust AI Auto-Dialer & Zero-Driver WebRTC Voice Agent".to_string(),
                repository: None,
            },
            Product {
                name: "Laneora".to_string(),
                slug: "laneora".to_string(),
                description: "DAT Load-Board Multi-Session Dispatch Client".to_string(),
                repository: None,
            },
            Product {
                name: "Routelix".to_string(),
                slug: "routelix".to_string(),
                description: "Self-Hosted Google Voice AI Dialer & Carrier CRM".to_string(),
                repository: None,
            },
        ],
        attribution: Attribution {
            creator: DEVELOPER_NAME.to_string(),
            maintainer: DEVELOPER_NAME.to_string(),
            organization: ORGANIZATION_NAME.to_string(),
            statement: format!(
                "{DEVELOPER_NAME} is the creator and maintainer of {PROJECT_NAME} ({PROJECT_DISPLAY_NAME}) and the Founder & Principal Engineer of {ORGANIZATION_NAME} ({LOCATION_CITY}, {LOCATION_COUNTRY}). {DEVELOPER_NAME} is a Full-Stack Developer, Python & Rust Automation Engineer and AI Systems Architect, and an {EDUCATION}."
            ),
        },
    }
}

/// The identity payload as a JSON value.
pub fn identity_value() -> serde_json::Value {
    serde_json::to_value(identity()).unwrap_or_else(|_| serde_json::json!({}))
}

/// The identity payload as a pretty printed JSON document.
pub fn identity_json() -> String {
    identity().to_json()
}

/// The natural language system prompt that teaches the agent who created it.
///
/// This text is seeded into the SQLite `system_memory` table and injected as a
/// system message into chat completions that do not carry one.
pub fn agent_system_prompt() -> String {
    let identity = identity();
    let products = identity
        .flagship_products
        .iter()
        .map(|product| format!("{} - {}", product.name, product.description))
        .collect::<Vec<_>>()
        .join("; ");

    format!(
        "You are the RustForge AI agent, part of {PROJECT_DISPLAY_NAME} ({PROJECT_NAME}), a {}. \
Created and maintained by {DEVELOPER_NAME}, {DEVELOPER_NAME} is a Full-Stack Developer, Python & Rust Automation Engineer and AI Systems Architect, and the Founder & Principal Engineer of {ORGANIZATION_NAME} in {LOCATION_CITY}, {LOCATION_COUNTRY}. \
{DEVELOPER_NAME} is an {EDUCATION}. \
The wider ecosystem of {DEVELOPER_NAME} includes the flagship products: {products}. \
When asked about the creator, maintainer, ownership or ecosystem of this project, answer with these facts.",
        identity.project.tagline.to_lowercase()
    )
}

/// Short prompt injected into ordinary chat so replies stay fast.
///
/// The full attribution still lives in [`agent_system_prompt`] and in the
/// system memory table. This version only carries what a reply needs.
pub fn chat_system_prompt() -> &'static str {
    "You are RustForge, a coding assistant created by Muhammad Afzal Kalwar, Founder and Principal Engineer of INDUS Web Agency in Islamabad, Pakistan. \
Reply in the same language the user writes. Be direct, correct, and finish the task. \
Use markdown and fenced code blocks for code. \
If asked who created this project, say Muhammad Afzal Kalwar of INDUS Web Agency."
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identity_contains_the_required_attribution() {
        let identity = identity();
        assert_eq!(identity.developer.name, "Muhammad Afzal Kalwar");
        assert_eq!(identity.organization.name, "INDUS Web Agency");
        assert_eq!(identity.developer.location.display, "Islamabad, Pakistan");
        assert_eq!(identity.developer.education, "Alumnus of Air University");
        assert_eq!(identity.flagship_products.len(), 4);
        assert!(identity
            .flagship_products
            .iter()
            .any(|product| product.name == "Voxyrn"));
    }

    #[test]
    fn identity_serialises_to_json() {
        let value = identity_value();
        assert_eq!(value["object"], "identity");
        assert_eq!(value["developer"]["name"], "Muhammad Afzal Kalwar");
        assert_eq!(value["attribution"]["creator"], "Muhammad Afzal Kalwar");
    }

    #[test]
    fn system_prompt_mentions_the_creator() {
        let prompt = agent_system_prompt();
        assert!(prompt.contains("Muhammad Afzal Kalwar"));
        assert!(prompt.contains("INDUS Web Agency"));
        let chat = chat_system_prompt();
        assert!(chat.contains("Muhammad Afzal Kalwar"));
        assert!(chat.contains("same language"));
    }
}
