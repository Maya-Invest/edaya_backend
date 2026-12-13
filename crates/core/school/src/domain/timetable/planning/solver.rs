use super::*;

fn rank(cell: &Cell, attempt: u32) -> u32 {
    if attempt == 0 {
        return 0;
    }
    format!("{}:{}", cell.date, cell.period_definition_id)
        .chars()
        .fold(attempt, |hash, c| {
            (hash ^ (c as u32)).wrapping_mul(16777619)
        })
}
fn candidates<'a>(
    cells: &'a [Cell],
    d: &Demand,
    table: &Occupancy,
    settings: &Settings,
    attempt: u32,
) -> Vec<&'a [Cell]> {
    let mut blocks = vec![];
    for i in 0..cells.len() {
        for span in d.min..=d.max.min(cells.len() - i) {
            let block = &cells[i..i + span];
            if block[0].date != block[span - 1].date
                || block[span - 1].weekly_index != block[0].weekly_index + span - 1
            {
                break;
            }
            if table.compatible(d, block, settings.gap) {
                blocks.push(block)
            }
        }
    }
    blocks.sort_by_cached_key(|v| {
        (
            !settings.preferred.contains(&v[0].period_definition_id),
            rank(&v[0], attempt),
            v[0].starts_at,
            std::cmp::Reverse(v.len()),
            v[0].period_definition_id.clone(),
        )
    });
    blocks
}
fn compatible(left: &[Cell], right: &[Cell], gap: u32) -> bool {
    (left[0].date - right[0].date).num_days().abs() >= gap as i64
        && !left.iter().any(|a| {
            right
                .iter()
                .any(|b| a.starts_at < b.ends_at && b.starts_at < a.ends_at)
        })
}
/// Evaluate a block by how many of the remaining periods would still fit.
fn choose<'a>(blocks: &[&'a [Cell]], remaining: usize, settings: &Settings) -> Option<&'a [Cell]> {
    let mut best = None;
    let mut highest = (0, 0, false);
    for &first in blocks.iter().filter(|b| b.len() <= remaining) {
        let mut selected = vec![first];
        let mut left = remaining - first.len();
        while left > 0 {
            let mut next = None;
            let mut longest = 0;
            for &candidate in blocks {
                if candidate.len() > left || candidate.len() <= longest {
                    continue;
                }
                if selected
                    .iter()
                    .all(|v| compatible(v, candidate, settings.gap))
                {
                    next = Some(candidate);
                    longest = candidate.len();
                    if longest == left {
                        break;
                    }
                }
            }
            let Some(block) = next else { break };
            selected.push(block);
            left -= longest;
        }
        let score = (
            remaining - left,
            first.len(),
            settings.preferred.contains(&first[0].period_definition_id),
        );
        if score > highest {
            highest = score;
            best = Some(first)
        }
    }
    best
}
impl Demand {
    pub(super) fn place(&self, cells: &[Cell], table: &mut Occupancy) -> Placement {
        let placement = Placement {
            class_subject_id: self.id.clone(),
            display_label: self.label.clone(),
            teacher_ids: self.teachers.clone(),
            cell: cells[0].clone(),
            span: cells.len(),
            cells: cells.to_vec(),
        };
        table.add(&self.group, &placement);
        placement
    }
    pub(super) fn unmet(&self, week: NaiveDate, table: &Occupancy) -> Option<Unmet> {
        let placed = table.placed(self, week);
        (placed < self.count).then(|| Unmet {
            class_subject_id: self.id.clone(),
            week_key: week,
            required: self.count,
            placed,
        })
    }
}
struct OptionsForSubject<'a> {
    demand: &'a Demand,
    blocks: Vec<&'a [Cell]>,
    remaining: usize,
    priority: f64,
}

impl OptionsForSubject<'_> {
    fn capacity(&self) -> f64 {
        let starts = self
            .blocks
            .iter()
            .copied()
            .flatten()
            .map(|cell| cell.starts_at)
            .collect::<HashSet<_>>();
        starts.len() as f64 / self.remaining as f64
    }
}

pub(super) fn solve(
    demands: &[&Demand],
    cells: &[Cell],
    table: &mut Occupancy,
    settings: &Settings,
    attempt: Option<u32>,
) -> Vec<Placement> {
    let Some(first) = cells.first() else {
        return vec![];
    };
    let mut subjects = vec![];
    for &demand in demands {
        let remaining = demand
            .count
            .saturating_sub(table.placed(demand, first.week_key));
        if remaining == 0 {
            continue;
        }
        let blocks = candidates(cells, demand, table, settings, attempt.unwrap_or_default());
        let mut subject = OptionsForSubject {
            demand,
            remaining,
            priority: blocks.len() as f64,
            blocks,
        };
        if attempt.is_some() {
            subject.priority = subject.capacity();
        }
        subjects.push(subject);
    }
    let mut out = vec![];
    // During school repair priority changes with capacity. Each subject occurs
    // once, so only its class and shared teachers can lose options as we place it.
    while let Some((index, _)) = subjects.iter().enumerate().min_by(|(_, a), (_, b)| {
        a.priority
            .total_cmp(&b.priority)
            .then_with(|| b.demand.count.cmp(&a.demand.count))
            .then_with(|| a.demand.id.as_str().cmp(b.demand.id.as_str()))
    }) {
        let OptionsForSubject {
            demand,
            mut blocks,
            mut remaining,
            ..
        } = subjects.swap_remove(index);
        let before = out.len();
        while let Some(block) = choose(&blocks, remaining, settings) {
            out.push(demand.place(block, table));
            remaining -= block.len();
            if remaining == 0 {
                break;
            }
            blocks.retain(|v| compatible(v, block, settings.gap))
        }
        if before == out.len() {
            continue;
        }
        for other in &mut subjects {
            if other.demand.group == demand.group
                || demand
                    .teachers
                    .iter()
                    .any(|t| other.demand.teachers.contains(t))
            {
                other
                    .blocks
                    .retain(|b| out[before..].iter().all(|p| compatible(b, &p.cells, 0)));
                if attempt.is_some() {
                    other.priority = other.capacity();
                }
            }
        }
    }
    out
}
