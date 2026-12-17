//! What the blocker can keep out of pages, for the user to choose from.

use serde::{Deserialize, Serialize};

/// What a filter list is for. The blocker keeps a category out everywhere,
/// or lets it through, and the user may let one through on a single site.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Category {
    Ads,
    Trackers,
    Annoyances,
}

impl Category {
    pub const ALL: [Category; 3] = [Category::Ads, Category::Trackers, Category::Annoyances];

    pub fn label(self) -> &'static str {
        match self {
            Category::Ads => "Ads",
            Category::Trackers => "Trackers",
            Category::Annoyances => "Annoyances",
        }
    }

    /// What the category keeps out, in a few words.
    pub fn hint(self) -> &'static str {
        match self {
            Category::Ads => "Banners, video ads and the scripts that place them.",
            Category::Trackers => "Analytics and the scripts that follow you from site to site.",
            Category::Annoyances => {
                "Cookie notices, newsletter prompts and social buttons that pages load from elsewhere."
            }
        }
    }

    /// Names the category in files. Never changes for a category.
    pub fn id(self) -> &'static str {
        match self {
            Category::Ads => "ads",
            Category::Trackers => "trackers",
            Category::Annoyances => "annoyances",
        }
    }

    fn bit(self) -> u8 {
        1 << self as u8
    }
}

/// Some of the categories.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Categories(u8);

impl Categories {
    pub const NONE: Categories = Categories(0);

    pub fn contains(self, category: Category) -> bool {
        self.0 & category.bit() != 0
    }

    pub fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// These, with `category` among them or not.
    #[must_use]
    pub fn with(self, category: Category, among: bool) -> Self {
        if among {
            Categories(self.0 | category.bit())
        } else {
            Categories(self.0 & !category.bit())
        }
    }

    /// The categories, in the order they are always told in.
    pub fn iter(self) -> impl Iterator<Item = Category> {
        Category::ALL
            .into_iter()
            .filter(move |category| self.contains(*category))
    }
}

impl FromIterator<Category> for Categories {
    fn from_iter<T: IntoIterator<Item = Category>>(categories: T) -> Self {
        categories
            .into_iter()
            .fold(Categories::NONE, |all, category| all.with(category, true))
    }
}

/// A language whose sites have filter lists of their own: the general lists
/// are made for sites in English.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Region {
    Chinese,
    Dutch,
    French,
    German,
    Italian,
    Polish,
    Portuguese,
    Russian,
    Spanish,
}

impl Region {
    pub const ALL: [Region; 9] = [
        Region::Chinese,
        Region::Dutch,
        Region::French,
        Region::German,
        Region::Italian,
        Region::Polish,
        Region::Portuguese,
        Region::Russian,
        Region::Spanish,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Region::Chinese => "Chinese",
            Region::Dutch => "Dutch",
            Region::French => "French",
            Region::German => "German",
            Region::Italian => "Italian",
            Region::Polish => "Polish",
            Region::Portuguese => "Portuguese",
            Region::Russian => "Russian",
            Region::Spanish => "Spanish",
        }
    }
}

/// What the user decided for one site.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SiteRule {
    /// The blocker leaves the site alone.
    Exempt,
    /// These categories are let through on the site.
    LetsThrough(Categories),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn categories_are_told_in_one_order() {
        let some: Categories = [Category::Annoyances, Category::Ads].into_iter().collect();
        assert_eq!(
            some.iter().collect::<Vec<_>>(),
            [Category::Ads, Category::Annoyances]
        );
        assert!(!some.contains(Category::Trackers));
        assert!(
            some.with(Category::Ads, false)
                .with(Category::Annoyances, false)
                .is_empty()
        );
    }
}
