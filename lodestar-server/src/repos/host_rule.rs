//! D2 (design 4.3): which channel each host of a repo is on, from the host lists its flake
//! names at each evaluated channel's head. Pure: no IO, no git, no Nix.

use std::collections::{BTreeMap, BTreeSet};

use crate::config::ManagedHost;

/// What `lodestar.hosts` named, read at one channel's own head.
pub struct ChannelHosts<'a> {
    pub channel: &'a str,
    pub hosts: &'a [ManagedHost],
}

/// Resolves every host's channel (4.3): a host is on channel C when the list read at head(C)
/// names it with `channel == C`. `precedence` must list exactly the channels of `evaluated`,
/// ordered from the one that wins a tie to the one that loses it (the promote pair's `from`
/// then `to`, then every other evaluated channel by name - the caller's job to order, see
/// `hosts_eval::channels_to_evaluate`). A host no evaluated head claims keeps its channel from
/// `previous` (the repo's last resolved list); with no entry there either it is not managed yet,
/// and is left out of the result.
pub fn resolve_channels(
    evaluated: &[ChannelHosts<'_>],
    precedence: &[&str],
    previous: &[ManagedHost],
) -> Vec<ManagedHost> {
    let rank_of = |channel: &str| {
        precedence
            .iter()
            .position(|candidate| *candidate == channel)
    };
    let mut winners: BTreeMap<String, (usize, ManagedHost)> = BTreeMap::new();
    for list in evaluated {
        let Some(list_rank) = rank_of(list.channel) else {
            continue;
        };
        for host in list.hosts {
            if host.channel != list.channel {
                continue;
            }
            winners
                .entry(host.name.clone())
                .and_modify(|(rank, winner)| {
                    if list_rank < *rank {
                        *rank = list_rank;
                        *winner = host.clone();
                    }
                })
                .or_insert_with(|| (list_rank, host.clone()));
        }
    }
    let claimed: BTreeSet<String> = winners.keys().cloned().collect();
    let mut result: Vec<ManagedHost> = winners.into_values().map(|(_, host)| host).collect();
    for host in previous {
        if !claimed.contains(&host.name) {
            result.push(host.clone());
        }
    }
    result.sort_by(|a, b| a.name.cmp(&b.name));
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn host(name: &str, channel: &str) -> ManagedHost {
        ManagedHost {
            name: name.into(),
            system: "x86_64-linux".into(),
            user: "alice".into(),
            channel: channel.into(),
            os: "linux".into(),
            node_id: None,
            dns_name: None,
            role: None,
            location: None,
        }
    }

    #[test]
    fn channel_rule_a_host_is_on_the_channel_whose_own_head_names_it() {
        let hosts = [host("a", "stable")];
        let evaluated = [ChannelHosts {
            channel: "stable",
            hosts: &hosts,
        }];
        let result = resolve_channels(&evaluated, &["stable"], &[]);
        assert_eq!(result, vec![host("a", "stable")]);
    }

    #[test]
    fn channel_rule_a_head_naming_a_host_under_another_channel_does_not_claim_it() {
        // head(stable) lists `a` with channel "unstable": that is not a claim for "stable".
        let hosts = [host("a", "unstable")];
        let evaluated = [ChannelHosts {
            channel: "stable",
            hosts: &hosts,
        }];
        let result = resolve_channels(&evaluated, &["stable"], &[]);
        assert!(result.is_empty());
    }

    #[test]
    fn channel_rule_two_heads_claiming_a_host_are_broken_by_precedence() {
        let unstable_hosts = [host("a", "unstable")];
        let stable_hosts = [host("a", "stable")];
        let evaluated = [
            ChannelHosts {
                channel: "unstable",
                hosts: &unstable_hosts,
            },
            ChannelHosts {
                channel: "stable",
                hosts: &stable_hosts,
            },
        ];
        // promote.from (unstable) before promote.to (stable): unstable wins.
        let result = resolve_channels(&evaluated, &["unstable", "stable"], &[]);
        assert_eq!(result, vec![host("a", "unstable")]);
    }

    #[test]
    fn channel_rule_ties_outside_the_promote_pair_break_by_name() {
        let alpha_hosts = [host("a", "alpha")];
        let beta_hosts = [host("a", "beta")];
        let evaluated = [
            ChannelHosts {
                channel: "beta",
                hosts: &beta_hosts,
            },
            ChannelHosts {
                channel: "alpha",
                hosts: &alpha_hosts,
            },
        ];
        let result = resolve_channels(&evaluated, &["alpha", "beta"], &[]);
        assert_eq!(result, vec![host("a", "alpha")]);
    }

    #[test]
    fn channel_rule_an_unclaimed_host_keeps_its_previous_channel() {
        // `a` changed channel on unstable's flake, not promoted yet: neither head's own-channel
        // entry matches, so it is unclaimed this round.
        let unstable_hosts = [host("a", "stable")];
        let stable_hosts = [host("a", "unstable")];
        let evaluated = [
            ChannelHosts {
                channel: "unstable",
                hosts: &unstable_hosts,
            },
            ChannelHosts {
                channel: "stable",
                hosts: &stable_hosts,
            },
        ];
        let previous = [host("a", "unstable")];
        let result = resolve_channels(&evaluated, &["unstable", "stable"], &previous);
        assert_eq!(result, vec![host("a", "unstable")]);
    }

    #[test]
    fn channel_rule_an_unclaimed_host_with_no_previous_entry_is_not_managed() {
        let unstable_hosts = [host("a", "stable")];
        let stable_hosts = [host("a", "unstable")];
        let evaluated = [
            ChannelHosts {
                channel: "unstable",
                hosts: &unstable_hosts,
            },
            ChannelHosts {
                channel: "stable",
                hosts: &stable_hosts,
            },
        ];
        let result = resolve_channels(&evaluated, &["unstable", "stable"], &[]);
        assert!(result.is_empty());
    }
}
