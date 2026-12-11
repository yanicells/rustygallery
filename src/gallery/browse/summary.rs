use crate::gallery::Filter;
use crate::media::FolderCount;

/// The titlebar count (D7): this folder's own items, or "N of M · Kind" with a
/// chip, "Folders only" when it holds only subfolders, or "0 items" when empty.
pub(crate) fn count_label(
    own: FolderCount,
    has_subfolders: bool,
    filter: Filter,
    shown: usize,
) -> String {
    if own.media == 0 {
        return if has_subfolders {
            "Folders only".into()
        } else {
            "0 items".into()
        };
    }
    let kind = match filter {
        Filter::All => {
            let items = plural(own.media, "item");
            return if own.videos == 0 {
                items
            } else {
                format!("{items} · {}", plural(own.videos, "video"))
            };
        }
        Filter::Images => "Photos",
        Filter::Videos => "Videos",
        Filter::Favorites => "Starred",
    };
    format!("{shown} of {} · {kind}", own.media)
}

/// The count's tooltip: the recursive total, or that it is still counting.
pub(crate) fn recursive_tip(total: Option<FolderCount>) -> String {
    match total {
        Some(c) => format!("{} with subfolders", group(c.media)),
        None => "Counting subfolders…".into(),
    }
}

fn plural(n: u32, noun: &str) -> String {
    if n == 1 {
        format!("1 {noun}")
    } else {
        format!("{} {noun}s", group(n))
    }
}

/// 1204 → "1,204".
pub(crate) fn group(n: u32) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c(media: u32, videos: u32) -> FolderCount {
        FolderCount { media, videos }
    }

    #[test]
    fn titlebar_count_reads_like_the_spec() {
        assert_eq!(
            count_label(c(32, 9), false, Filter::All, 32),
            "32 items · 9 videos"
        );
        assert_eq!(count_label(c(1, 0), false, Filter::All, 1), "1 item");
        assert_eq!(
            count_label(c(68, 64), true, Filter::Videos, 64),
            "64 of 68 · Videos"
        );
        assert_eq!(count_label(c(0, 0), true, Filter::All, 0), "Folders only");
        assert_eq!(count_label(c(0, 0), false, Filter::All, 0), "0 items");
        assert_eq!(recursive_tip(Some(c(214, 41))), "214 with subfolders");
    }

    #[test]
    fn thousands_are_grouped() {
        assert_eq!(group(1204), "1,204");
        assert_eq!(group(100000), "100,000");
        assert_eq!(group(98), "98");
    }
}
