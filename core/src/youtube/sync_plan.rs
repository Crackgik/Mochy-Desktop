// works out what has to change on each side, and rather leaves a song where it is than lose one by mistake

use std::collections::HashSet;

type Ids = HashSet<String>;

// more songs than this gone at once, and over a tenth of them all, is a list that came back short rather than someone tidying up
const MOST_AT_ONCE: usize = 20;
// youtube only shows about this many liked songs, so past it older ones fall off without anyone unliking them
const LONGEST_LIST: usize = 4_900;

fn is_too_many(gone: usize, of: usize) -> bool {
    gone > MOST_AT_ONCE && gone * 10 > of
}

// what one side dropped since both agreed, or none when its list can't be trusted to say so
fn dropped(kept: &Ids, side: &Ids, both: &Ids, is_whole: bool) -> Option<Ids> {
    let gone: Ids = both.iter().filter(|id| kept.contains(*id) && !side.contains(*id)).cloned().collect();
    if gone.is_empty() {
        return Some(gone);
    }
    let is_trusted = is_whole && !side.is_empty() && !is_too_many(gone.len(), both.len());
    is_trusted.then_some(gone)
}

// likes youtube took off since the last sync, seen is what it listed then
pub(super) fn unliked_there(here: &Ids, there: &Ids, seen: Option<&Ids>, is_whole: bool) -> Option<Ids> {
    // the first sync has nothing to compare with, so it takes nothing off
    let Some(seen) = seen else { return Some(Ids::new()) };
    dropped(here, there, seen, is_whole && there.len() < LONGEST_LIST)
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Plan {
    pub add_here: Ids,
    pub take_here: Ids,
    pub add_there: Ids,
    pub take_there: Ids,
}

// both is what the two sides agreed on last time, none when they never have
pub(super) fn plan(here: &Ids, there: &Ids, both: Option<&Ids>, is_mine: bool, is_whole: bool) -> Plan {
    let nothing = Ids::new();
    let both = both.unwrap_or(&nothing);
    let only = |a: &Ids, b: &Ids| -> Ids { a.iter().filter(|id| !b.contains(*id) && !both.contains(*id)).cloned().collect() };
    let mut plan = Plan { add_here: only(there, here), take_here: dropped(here, there, both, is_whole).unwrap_or_default(), ..Plan::default() };
    // someone else's playlist is only ever followed
    if is_mine {
        // with a gap in the list a song could be there already, and adding it again would double it
        if is_whole {
            plan.add_there = only(here, there);
        }
        let gone: Ids = both.iter().filter(|id| there.contains(*id) && !here.contains(*id)).cloned().collect();
        if !is_too_many(gone.len(), both.len()) {
            plan.take_there = gone;
        }
    }
    plan
}

// what both sides agree on afterwards, keeping songs that are still only on one side in mind so the next sync knows them
pub(super) fn agreed(here: &Ids, there: &Ids, both: Option<&Ids>) -> Ids {
    let shared = here.intersection(there).cloned();
    let unsettled = both.into_iter().flatten().filter(|id| here.contains(*id) != there.contains(*id)).cloned();
    shared.chain(unsettled).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(names: &str) -> Ids {
        names.split_whitespace().map(str::to_string).collect()
    }

    fn many(from: usize, to: usize) -> Ids {
        (from..to).map(|n| n.to_string()).collect()
    }

    #[test]
    fn changes_go_both_ways() {
        let found = plan(&ids("a b new"), &ids("a c fresh"), Some(&ids("a b c")), true, true);
        assert_eq!(found, Plan { add_here: ids("fresh"), take_here: ids("b"), add_there: ids("new"), take_there: ids("c") });
        let someone_elses = plan(&ids("a b new"), &ids("a c fresh"), Some(&ids("a b c")), false, true);
        assert_eq!(someone_elses, Plan { add_here: ids("fresh"), take_here: ids("b"), ..Plan::default() });
        // a song taken out of someone else's playlist here stays out
        assert_eq!(agreed(&ids("a fresh"), &ids("a c fresh"), Some(&ids("a b c"))), ids("a c fresh"));
    }

    #[test]
    fn the_first_sync_only_adds() {
        let found = plan(&ids("a b"), &ids("b c"), None, true, true);
        assert_eq!(found, Plan { add_here: ids("c"), add_there: ids("a"), ..Plan::default() });
        assert_eq!(unliked_there(&ids("a b"), &ids("b"), None, true), Some(Ids::new()));
    }

    #[test]
    fn a_list_that_cannot_be_right_takes_nothing_out() {
        let here = many(0, 100);
        assert_eq!(plan(&here, &Ids::new(), Some(&here), true, true), Plan::default());
        assert_eq!(plan(&here, &many(0, 50), Some(&here), true, true), Plan::default());
        assert_eq!(plan(&here, &many(0, 95), Some(&here), true, false), Plan::default());
        assert_eq!(plan(&here, &many(0, 95), Some(&here), true, true).take_here, many(95, 100));
        // a library put back from an old copy mustn't empty the playlist on youtube
        assert_eq!(plan(&many(0, 10), &here, Some(&here), true, true), Plan::default());
        assert_eq!(unliked_there(&here, &many(0, 50), Some(&here), true), None);
        assert_eq!(unliked_there(&here, &many(0, 95), Some(&here), true), Some(many(95, 100)));
        let long = many(0, 6000);
        assert_eq!(unliked_there(&long, &many(5, 5000), Some(&many(0, 5000)), true), None);
    }

    #[test]
    fn a_like_youtube_never_had_stays() {
        assert_eq!(unliked_there(&ids("a imported"), &ids("a"), Some(&ids("a gone")), true), Some(Ids::new()));
    }
}
