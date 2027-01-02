//! What the set's scripts may send between them: so many a second, and a burst saved up, as one script
//! may alone. While several are busy each has an equal share that the others can't take, and what one
//! leaves is for whoever asks next. So a clip that asks for a little is never cut for one that asks for
//! too much.
use crate::script::{BURST, Charge, RATE};
use std::time::{Duration, Instant};

/// A script that has asked for nothing for this long has no share kept for it.
const IDLE: Duration = Duration::from_secs(1);

pub(super) struct Pool {
    /// All there is to spend, the shares in it.
    left: f64,
    /// As far as it has been filled.
    at: Option<Instant>,
}

/// One script's part of it.
#[derive(Default)]
pub(super) struct Share {
    /// What is kept for it.
    own: f64,
    /// When it last asked for anything.
    busy: Option<Instant>,
    /// The cost of what it was last refused, which its share may save up to: a row of many lines costs more
    /// at once than an equal part of a burst.
    wants: f64,
}

impl Share {
    fn is_busy(&self, now: Instant) -> bool {
        let idle = |busy: Instant| now.saturating_duration_since(busy) >= IDLE;
        self.busy.is_some_and(|busy| !idle(busy))
    }
}

impl Pool {
    pub fn new() -> Self {
        Self {
            left: BURST,
            at: None,
        }
    }

    /// Let time go to `now`, and give each of `shares` its part. Gives what there is beside them for the one
    /// at `who` to spend: all it wants where no other is busy, since its own limit is as low as the set's.
    pub fn fill<'a>(
        &mut self,
        now: Instant,
        shares: impl Iterator<Item = &'a mut Share>,
        who: usize,
    ) -> Spare {
        let at = self.at.replace(now).unwrap_or(now);
        let came = now.saturating_duration_since(at).as_secs_f64() * RATE;
        self.left = (self.left + came).min(BURST);
        let (mut busy, mut alone) = (Vec::new(), true);
        for (index, share) in shares.enumerate() {
            if share.is_busy(now) {
                alone &= index == who;
                busy.push(share);
            } else {
                *share = Share::default();
            }
        }
        if alone {
            for share in busy {
                share.own = 0.0;
            }
            return Spare::All;
        }
        let count = busy.len() as f64;
        let kept: f64 = busy.iter().map(|share| share.own).sum();
        let mut spare = (self.left - kept).max(0.0);
        for share in busy {
            // Half of a burst is kept between them, and the rest is for the first that needs it.
            let most = (BURST / 2.0 / count).max(share.wants);
            let given = (came / count).min(most - share.own).clamp(0.0, spare);
            share.own += given;
            spare -= given;
        }
        Spare::Some(spare)
    }

    /// Pay what is owed; or spend what something new costs, from `share` and then from `spare`, or nothing
    /// where they don't come to it. A ramp mustn't take those under way, with the `others` a second of the
    /// other scripts', past the limit: once begun it is always paid.
    pub fn charge(
        &mut self,
        share: &mut Share,
        (spare, others): (&mut Spare, f64),
        charge: Charge,
        now: Instant,
    ) -> bool {
        match charge {
            Charge::Owed(cost) => {
                share.busy = Some(now);
                let own = share.own.min(cost);
                share.own -= own;
                if let Spare::Some(spare) = spare {
                    *spare = (*spare - (cost - own)).max(0.0);
                }
                // It may owe: what comes next pays for that first.
                self.left -= cost;
                true
            }
            Charge::New { each_second, .. } if others + each_second > RATE => {
                share.busy = Some(now);
                false
            }
            Charge::New { cost, .. } => self.spend(share, spare, cost, now),
        }
    }

    fn spend(&mut self, share: &mut Share, spare: &mut Spare, cost: f64, now: Instant) -> bool {
        share.busy = Some(now);
        if let Spare::Some(spare) = spare {
            if share.own + *spare < cost {
                share.wants = cost.min(BURST);
                return false;
            }
            share.wants = 0.0;
            let own = share.own.min(cost);
            share.own -= own;
            *spare -= cost - own;
        }
        self.left = (self.left - cost).max(0.0);
        true
    }
}

/// What a script may spend beside its share.
#[derive(Debug, PartialEq)]
pub(super) enum Spare {
    All,
    Some(f64),
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What each of several scripts sends in its tenth second, asked in turn every 20 ms for so many
    /// messages a second, each of `cost`.
    fn sent(asks: &[f64], cost: f64) -> Vec<f64> {
        let begun = Instant::now();
        let mut pool = Pool::new();
        let mut shares: Vec<Share> = asks.iter().map(|_| Share::default()).collect();
        let (mut owed, mut sent) = (vec![0.0; asks.len()], vec![0.0; asks.len()]);
        for pass in 0..500u32 {
            let now = begun + Duration::from_millis(20) * pass;
            for index in 0..asks.len() {
                let mut spare = pool.fill(now, shares.iter_mut(), index);
                owed[index] += asks[index] / 50.0;
                while owed[index] >= cost {
                    owed[index] -= cost;
                    if pool.spend(&mut shares[index], &mut spare, cost, now) && pass >= 450 {
                        sent[index] += cost;
                    }
                }
                let kept: f64 = shares.iter().map(|share| share.own).sum();
                assert!(pool.left >= -1e-6 && kept <= pool.left + 1e-6);
            }
        }
        sent
    }

    #[test]
    fn one_alone_has_only_its_own_limit_and_with_another_a_burst_is_shared() {
        let (now, mut pool) = (Instant::now(), Pool::new());
        let mut shares = [Share::default(), Share::default()];
        let mut spare = pool.fill(now, shares.iter_mut(), 0);
        assert_eq!(spare, Spare::All);
        assert!((0..200).all(|_| pool.spend(&mut shares[0], &mut spare, 1.0, now)));
        // What it spent is gone from what another that begins has.
        let mut spare = pool.fill(now, shares.iter_mut(), 1);
        let went = (0..400).filter(|_| pool.spend(&mut shares[1], &mut spare, 1.0, now));
        assert_eq!(went.count(), BURST as usize - 200);
    }

    #[test]
    fn the_busy_share_it_equally_and_one_that_asks_for_little_is_never_cut() {
        for asks in [
            &[1000.0, 1000.0][..],
            &[1000.0; 4],
            &[100.0, 1000.0, 1000.0],
        ] {
            let sent = sent(asks, 1.0);
            let all: f64 = sent.iter().sum();
            assert!((all - 1000.0).abs() <= 20.0, "{asks:?}: {sent:?}");
            let fair = 1000.0 / asks.len() as f64;
            for (asked, sent) in asks.iter().zip(&sent) {
                assert!(*sent >= asked.min(fair) - 20.0, "{asks:?}: {sent:?}");
            }
        }
    }

    /// A row of many lines to several outputs costs more than an equal part of half a burst.
    #[test]
    fn a_row_that_costs_much_at_once_isn_t_starved_by_small_ones() {
        let sent = sent(&[1000.0, 1000.0, 1000.0, 1000.0], 60.0);
        assert!(sent.iter().all(|sent| *sent >= 180.0), "{sent:?}");
    }

    #[test]
    fn one_that_falls_silent_leaves_its_share_to_the_others() {
        let begun = Instant::now();
        let (mut pool, mut shares) = (Pool::new(), [Share::default(), Share::default()]);
        let mut sent = 0;
        for pass in 0..200u32 {
            let now = begun + Duration::from_millis(20) * pass;
            let mut spare = pool.fill(now, shares.iter_mut(), 0);
            if pass < 50 {
                pool.spend(&mut shares[1], &mut spare, 1.0, now);
            }
            for _ in 0..20 {
                let went = pool.spend(&mut shares[0], &mut spare, 1.0, now);
                sent += u32::from(went && pass >= 150);
            }
        }
        assert!(sent >= 980, "{sent}");
    }
}
