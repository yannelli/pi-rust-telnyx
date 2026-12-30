//! Phone numbers in E.164 form, and who a call goes to.

use crate::config::{CallConfig, Contacts};
use crate::error::{Error, Result};

/// Words that mean the user in `to`, so no contact can have them as a name.
pub const OWNER_ALIASES: [&str; 3] = ["me", "owner", "myself"];

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Owner {
    pub name: Option<String>,
    pub number: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    pub number: String,
    pub name: Option<String>,
    pub is_owner: bool,
    /// The owner or a saved contact. Calls to them skip the confirm dialog by default.
    pub listed: bool,
}

impl Target {
    /// `Ada (+1 555-123-0000)`, or the number alone.
    pub fn describe(&self) -> String {
        let number = format_number(&self.number);
        match &self.name {
            Some(name) => format!("{name} ({number})"),
            None => number,
        }
    }
}

/// The E.164 form of `input`. Spaces, dots, dashes, and parentheses are ignored.
pub fn parse_e164(input: &str) -> Option<String> {
    let digits: String = input
        .trim()
        .strip_prefix('+')?
        .chars()
        .filter(|c| !c.is_whitespace() && !matches!(c, '(' | ')' | '.' | '-'))
        .collect();
    let valid = (7..=15).contains(&digits.len())
        && !digits.starts_with('0')
        && digits.bytes().all(|byte| byte.is_ascii_digit());
    valid.then(|| format!("+{digits}"))
}

/// North American numbers as `+1 555-123-4567`. Other numbers stay as they are.
pub fn format_number(e164: &str) -> String {
    match e164.strip_prefix("+1") {
        Some(local) if local.len() == 10 && local.bytes().all(|b| b.is_ascii_digit()) => {
            format!("+1 {}-{}-{}", &local[..3], &local[3..6], &local[6..])
        }
        _ => e164.to_owned(),
    }
}

/// Resolves `to`. Nothing, an owner alias, or the owner's name means the owner. A contact name
/// means that contact, in any case. Anything else must be a number.
pub fn resolve_target(to: Option<&str>, config: &CallConfig) -> Result<Target> {
    let CallConfig {
        owner, contacts, ..
    } = config;
    let wanted = to.unwrap_or_default().trim();
    let lowered = wanted.to_lowercase();
    let is_owner_name = owner
        .name
        .as_ref()
        .is_some_and(|name| name.trim().to_lowercase() == lowered);

    if wanted.is_empty() || OWNER_ALIASES.contains(&lowered.as_str()) || is_owner_name {
        let number = owner.number.clone().ok_or_else(|| {
            Error::new(
                "No owner number is set. Run /telnyx setup, or pass `to` as an E.164 number.",
            )
        })?;
        return Ok(owner_target(number, owner));
    }
    if let Some((name, number)) = contacts.named(wanted) {
        return Ok(Target {
            number: number.to_owned(),
            name: Some(name.to_owned()),
            is_owner: owner.number.as_deref() == Some(number),
            listed: true,
        });
    }
    let number = parse_e164(wanted).ok_or_else(|| {
        Error::new(format!(
            "\"{wanted}\" is not a saved contact or an E.164 number such as +15551234567."
        ))
    })?;
    if owner.number.as_ref() == Some(&number) {
        return Ok(owner_target(number, owner));
    }
    Ok(number_target(number, contacts))
}

fn owner_target(number: String, owner: &Owner) -> Target {
    Target {
        number,
        name: owner.name.clone(),
        is_owner: true,
        listed: true,
    }
}

fn number_target(number: String, contacts: &Contacts) -> Target {
    let name = contacts.with_number(&number).map(str::to_owned);
    Target {
        listed: name.is_some(),
        number,
        name,
        is_owner: false,
    }
}

/// Area codes of Alaska, Hawaii, Canada, and the other countries that share +1. Calls to them have
/// other prices.
const OUTSIDE_US_48: &str = "907 808 \
    204 226 236 249 250 257 263 289 306 343 354 365 367 368 382 403 416 418 428 431 437 438 450 460 \
    468 474 506 514 519 548 579 581 584 587 604 613 639 647 672 683 705 709 742 753 778 780 782 807 \
    819 825 867 873 879 902 905 942 \
    242 246 264 268 284 340 345 441 473 649 658 664 670 671 684 721 758 767 784 787 809 829 849 868 \
    869 876 939";

pub fn is_us48(e164: &str) -> bool {
    e164.strip_prefix("+1").is_some_and(|local| {
        local.len() == 10
            && local.bytes().all(|b| b.is_ascii_digit())
            && !OUTSIDE_US_48
                .split_whitespace()
                .any(|area| area == &local[..3])
    })
}

#[cfg(test)]
mod tests;
