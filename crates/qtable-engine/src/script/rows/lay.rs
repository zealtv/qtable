//! Where each mark of a row falls in one pass, as shares of the pass, so a row is laid out once
//! whatever length it is given.
use super::super::beats::Beats;
use super::mark::{Mark, Sound, Via};
use super::seq::{Node, Seq};
use std::sync::Arc;

/// One hit of a pass.
pub(super) struct Laid {
    /// From the start of the pass; past its end for what a `_` at the row's start carries over.
    pub(super) start: Beats,
    pub(super) span: Beats,
    pub(super) mark: Arc<Mark>,
    /// The name it came through, which knows the ones round it.
    pub(super) via: Option<Arc<Via>>,
}

/// One pass of `seq`, in the order of time; None where it is cut too fine to count.
pub(super) fn lay(seq: &Seq, swing: Beats) -> Option<Vec<Laid>> {
    let mut hits = Vec::with_capacity(usize::try_from(seq.hits).unwrap_or(0));
    let mut layer = Layer {
        swing,
        hits: &mut hits,
    };
    layer.seq(seq, Beats::ZERO, Beats::ONE, true, None)?;
    Some(hits)
}

struct Layer<'h> {
    swing: Beats,
    hits: &'h mut Vec<Laid>,
}

impl Layer<'_> {
    /// Lay `seq` over `span` from `start`. `pairs` says that swing moves its own steps.
    fn seq(
        &mut self,
        seq: &Seq,
        start: Beats,
        span: Beats,
        pairs: bool,
        via: Option<&Arc<Via>>,
    ) -> Option<()> {
        let count = seq.tie + seq.steps.iter().map(|step| step.span).sum::<u64>();
        let step = span.split(count)?;
        let pairs = pairs && !seq.names && self.swing > Beats::ZERO;
        let edge = |index: u64| {
            let mut steps = Beats::whole(index)?;
            if pairs && index % 2 == 1 && index < count {
                steps = steps.add(self.swing)?;
            }
            start.add(step.times(steps)?)
        };
        // What the row ends on lasts over the loop, to the end of the holds it opens with.
        let over = edge(seq.tie)?.past(start)?;
        let mut edges = Vec::with_capacity(seq.steps.len());
        let mut at = seq.tie;
        for step in &seq.steps {
            let from = edge(at)?;
            at += step.span;
            let mut to = edge(at)?;
            if at == count {
                to = to.add(over)?;
            }
            edges.push((from, to.past(from)?));
        }
        for (step, (from, span)) in seq.steps.iter().zip(edges) {
            self.node(&step.node, from, span, via)?;
        }
        Some(())
    }

    fn node(
        &mut self,
        node: &Node,
        start: Beats,
        span: Beats,
        via: Option<&Arc<Via>>,
    ) -> Option<()> {
        match node {
            Node::Rest => {}
            Node::Hit(mark) => self.hits.push(Laid {
                start,
                span,
                mark: mark.clone(),
                via: via.cloned(),
            }),
            Node::Group(seq) => self.seq(seq, start, span, false, via)?,
            Node::Count(node, count) => {
                let each = span.split(*count)?;
                for index in 0..*count {
                    let from = start.add(each.times(Beats::whole(index)?)?)?;
                    self.node(node, from, each, via)?;
                }
            }
            Node::Ref { name, seq, spot } => {
                let via = Arc::new(Via {
                    name: name.clone(),
                    spot: *spot,
                    outer: via.cloned(),
                });
                self.seq(seq, start, span, true, Some(&via))?;
            }
        }
        Some(())
    }
}

/// The chords of a row that others count `over`, each from where it starts in the pass.
pub(super) struct Timeline {
    pub(super) chords: Vec<(Beats, Arc<Mark>)>,
    /// How long the row lasts; None for a bar.
    pub(super) length: Option<Beats>,
}

impl Timeline {
    pub(super) fn new(seq: &Seq, swing: Beats, length: Option<Beats>) -> Option<Self> {
        let mut chords = Vec::new();
        for hit in lay(seq, swing)? {
            if matches!(hit.mark.sound, Sound::Chord(_)) {
                let start = if hit.start < Beats::ONE {
                    hit.start
                } else {
                    hit.start.past(Beats::ONE)?
                };
                chords.push((start, hit.mark));
            }
        }
        chords.sort_by_key(|(start, _)| *start);
        Some(Self { chords, length })
    }
}
