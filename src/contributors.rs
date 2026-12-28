//! Who has written code for RenderCraft, for the thank-you in Help › About. `build.rs` reads git history when the app is
//! built, with this. The only names kept by hand are in `ALSO`.
//!
//! - Authors only: `Co-authored-by` lines aren't read.
//! - Bots (dependabot, github-actions, anything ending in `[bot]`) are left out.
//! - One person once: commits are put together by email, by GitHub login (from a users.noreply.github.com address) and by
//!   name (with or without its spaces), so a new laptop or a commit made on GitHub's website doesn't add a second name. `.mailmap` is honoured by git.
//! - In the order they first came, so whoever started it is first.
//!
//! (Also built into `build.rs`, so it uses nothing but std.)

#![allow(dead_code)]

/// People whose code isn't in the history, as a line of the log each (name, tab, email): they come last. With their GitHub
/// no-reply address, they are still named once when a commit of theirs is merged.
///
/// - Praveen Duddu (Praveenduddu on GitHub): pull request #81, which the `.glb` and `.dxf` import was taken up from.
pub const ALSO: &str = "Praveen Duddu\t119926998+Praveenduddu@users.noreply.github.com\n";

/// Is it a bot, or GitHub itself?
pub fn is_bot(name: &str, email: &str) -> bool {
    let bot = |s: &str| {
        let s = s.trim().to_lowercase();
        s.contains("[bot]") || s.ends_with("-bot") || s == "bot" || ["dependabot", "github-actions", "renovate", "web-flow"].iter().any(|b| s == *b || s.starts_with(&format!("{b} ")) || s.starts_with(&format!("{b}[")))
    };
    bot(name) || bot(email.split('@').next().unwrap_or("")) || email.trim().eq_ignore_ascii_case("noreply@github.com")
}

/// The login in a GitHub no-reply address (`123+name@users.noreply.github.com`, or `name@…`).
fn login(email: &str) -> Option<String> {
    let user = email.trim().to_lowercase().strip_suffix("@users.noreply.github.com")?.to_string();
    let user = user.split_once('+').map_or(user.as_str(), |(_, l)| l).to_string();
    (!user.is_empty() && user.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')).then_some(user)
}

/// The names, from `git log --reverse --format=%aN%x09%aE` (oldest first).
pub fn from_log(text: &str) -> Vec<String> {
    let mut people: Vec<String> = vec![];
    let mut keys: Vec<(String, usize)> = vec![];
    for line in text.lines() {
        let Some((name, email)) = line.split_once('\t') else { continue };
        let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
        let email = email.trim().to_lowercase();
        if name.is_empty() && email.is_empty() || is_bot(&name, &email) {
            continue;
        }
        let login = login(&email);
        let mine: Vec<String> = [(!email.is_empty()).then(|| format!("e:{email}")), login.as_ref().map(|l| format!("l:{l}")), (!name.is_empty()).then(|| format!("n:{}", name.to_lowercase().replace(' ', "")))].into_iter().flatten().collect();
        let who = match mine.iter().find_map(|k| keys.iter().find(|(o, _)| o == k).map(|(_, i)| *i)) {
            Some(i) => i,
            None => {
                people.push(if name.is_empty() { login.clone().unwrap_or_default() } else { name.clone() });
                people.len() - 1
            }
        };
        for k in mine {
            if !keys.iter().any(|(o, _)| *o == k) {
                keys.push((k, who));
            }
        }
    }
    people
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_person_once_in_the_order_they_came_and_no_bots() {
        let log = "Jason Sutter\tjason@example.com\n\
                   dependabot[bot]\t49699333+dependabot[bot]@users.noreply.github.com\n\
                   Rodrigo Siqueira\t141828+rsiqueira@users.noreply.github.com\n\
                   Jason Sutter\tjason@other-laptop.example\n\
                   github-actions\t41898282+github-actions[bot]@users.noreply.github.com\n\
                   GitHub\tnoreply@github.com\n\
                   Ming\tming@example.net\n";
        assert_eq!(from_log(log), ["Jason Sutter", "Rodrigo Siqueira", "Ming"]);
        assert!(from_log("").is_empty() && from_log("no tab here").is_empty());
    }

    #[test]
    fn someone_added_by_hand_is_named_once_after_their_code_is_merged_too() {
        let log = "Jason Sutter\tjason@example.com\n";
        assert_eq!(from_log(&format!("{log}{ALSO}")), ["Jason Sutter", "Praveen Duddu"]);
        let merged = format!("{log}Praveenduddu\tsomeone@example.com\nMing\tming@example.net\n");
        assert_eq!(from_log(&format!("{merged}{ALSO}")), ["Jason Sutter", "Praveenduddu", "Ming"]);
    }
}
