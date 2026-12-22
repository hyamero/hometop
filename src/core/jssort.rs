//! `Array.prototype.sort` as V8 runs it (third_party/v8/builtins/array-sort.tq): TimSort with
//! run detection, binary insertion for short runs and galloping merges. A comparator that is not
//! a total order (NaN counts as 0) still gives V8's order, and never panics.

const MIN_GALLOP_WINS: i64 = 7;

fn order<F: FnMut(usize, usize) -> f64>(compare: &mut F, a: usize, b: usize) -> f64 {
    let value = compare(a, b);
    if value.is_nan() { 0.0 } else { value }
}

fn gallop_left<F: FnMut(usize, usize) -> f64>(
    compare: &mut F,
    array: &[usize],
    key: usize,
    base: i64,
    length: i64,
    hint: i64,
) -> i64 {
    let at = |index: i64| array[(base + index) as usize];
    let mut last = 0;
    let mut offset = 1;
    if order(compare, at(hint), key) < 0.0 {
        let max = length - hint;
        while offset < max {
            if order(compare, at(hint + offset), key) >= 0.0 {
                break;
            }
            last = offset;
            offset = (offset << 1) + 1;
        }
        offset = offset.min(max);
        last += hint;
        offset += hint;
    } else {
        let max = hint + 1;
        while offset < max {
            if order(compare, at(hint - offset), key) < 0.0 {
                break;
            }
            last = offset;
            offset = (offset << 1) + 1;
        }
        offset = offset.min(max);
        let previous = last;
        last = hint - offset;
        offset = hint - previous;
    }
    last += 1;
    while last < offset {
        let middle = last + ((offset - last) >> 1);
        if order(compare, at(middle), key) < 0.0 {
            last = middle + 1;
        } else {
            offset = middle;
        }
    }
    offset
}

fn gallop_right<F: FnMut(usize, usize) -> f64>(
    compare: &mut F,
    array: &[usize],
    key: usize,
    base: i64,
    length: i64,
    hint: i64,
) -> i64 {
    let at = |index: i64| array[(base + index) as usize];
    let mut last = 0;
    let mut offset = 1;
    if order(compare, key, at(hint)) < 0.0 {
        let max = hint + 1;
        while offset < max {
            if order(compare, key, at(hint - offset)) >= 0.0 {
                break;
            }
            last = offset;
            offset = (offset << 1) + 1;
        }
        offset = offset.min(max);
        let previous = last;
        last = hint - offset;
        offset = hint - previous;
    } else {
        let max = length - hint;
        while offset < max {
            if order(compare, key, at(hint + offset)) < 0.0 {
                break;
            }
            last = offset;
            offset = (offset << 1) + 1;
        }
        offset = offset.min(max);
        last += hint;
        offset += hint;
    }
    last += 1;
    while last < offset {
        let middle = last + ((offset - last) >> 1);
        if order(compare, key, at(middle)) < 0.0 {
            offset = middle;
        } else {
            last = middle + 1;
        }
    }
    offset
}

enum Exit {
    Succeed,
    CopyRest,
}

struct Sorter<F> {
    work: Vec<usize>,
    compare: F,
    min_gallop: i64,
    runs: Vec<(i64, i64)>,
}

impl<F: FnMut(usize, usize) -> f64> Sorter<F> {
    fn put(&mut self, at: i64, element: usize) {
        self.work[at as usize] = element;
    }

    fn get(&self, at: i64) -> usize {
        self.work[at as usize]
    }

    fn copy_within(&mut self, from: i64, count: i64, to: i64) {
        let from = from as usize;
        self.work
            .copy_within(from..from + count as usize, to as usize);
    }

    fn copy_in(&mut self, source: &[usize], from: i64, count: i64, to: i64) {
        let from = from as usize;
        let to = to as usize;
        self.work[to..to + count as usize].copy_from_slice(&source[from..from + count as usize]);
    }

    fn reverse(&mut self, from: i64, to: i64) {
        self.work[from as usize..to as usize].reverse();
    }

    fn count_and_make_run(&mut self, low_start: i64, high: i64) -> i64 {
        let low = low_start + 1;
        if low == high {
            return 1;
        }
        let mut run = 2;
        let mut previous = self.get(low);
        let before = self.get(low - 1);
        let descending = order(&mut self.compare, previous, before) < 0.0;
        for index in low + 1..high {
            let current = self.get(index);
            let result = order(&mut self.compare, current, previous);
            if descending {
                if result >= 0.0 {
                    break;
                }
            } else if result < 0.0 {
                break;
            }
            previous = current;
            run += 1;
        }
        if descending {
            self.reverse(low_start, low_start + run);
        }
        run
    }

    fn binary_insertion_sort(&mut self, low: i64, start_start: i64, high: i64) {
        let mut start = if low == start_start {
            start_start + 1
        } else {
            start_start
        };
        while start < high {
            let mut left = low;
            let mut right = start;
            let pivot = self.get(start);
            while left < right {
                let middle = left + ((right - left) >> 1);
                let probe = self.get(middle);
                if order(&mut self.compare, pivot, probe) < 0.0 {
                    right = middle;
                } else {
                    left = middle + 1;
                }
            }
            let mut at = start;
            while at > left {
                let moved = self.get(at - 1);
                self.put(at, moved);
                at -= 1;
            }
            self.put(left, pivot);
            start += 1;
        }
    }

    fn run_length(&self, index: i64) -> i64 {
        self.runs[index as usize].1
    }

    fn invariant_holds(&self, index: i64) -> bool {
        if index < 2 {
            return true;
        }
        self.run_length(index - 2) > self.run_length(index - 1) + self.run_length(index)
    }

    fn merge_collapse(&mut self) {
        while self.runs.len() > 1 {
            let mut n = self.runs.len() as i64 - 2;
            if !self.invariant_holds(n + 1) || !self.invariant_holds(n) {
                if self.run_length(n - 1) < self.run_length(n + 1) {
                    n -= 1;
                }
                self.merge_at(n);
            } else if self.run_length(n) <= self.run_length(n + 1) {
                self.merge_at(n);
            } else {
                break;
            }
        }
    }

    fn merge_force_collapse(&mut self) {
        while self.runs.len() > 1 {
            let mut n = self.runs.len() as i64 - 2;
            if n > 0 && self.run_length(n - 1) < self.run_length(n + 1) {
                n -= 1;
            }
            self.merge_at(n);
        }
    }

    fn merge_at(&mut self, index: i64) {
        let (mut base_a, mut length_a) = self.runs[index as usize];
        let (base_b, mut length_b) = self.runs[index as usize + 1];
        self.runs[index as usize].1 = length_a + length_b;
        self.runs.remove(index as usize + 1);

        let key_right = self.get(base_b);
        let skipped = gallop_right(
            &mut self.compare,
            &self.work,
            key_right,
            base_a,
            length_a,
            0,
        );
        base_a += skipped;
        length_a -= skipped;
        if length_a == 0 {
            return;
        }
        let key_left = self.get(base_a + length_a - 1);
        length_b = gallop_left(
            &mut self.compare,
            &self.work,
            key_left,
            base_b,
            length_b,
            length_b - 1,
        );
        if length_b == 0 {
            return;
        }
        if length_a <= length_b {
            self.merge_low(base_a, length_a, base_b, length_b);
        } else {
            self.merge_high(base_a, length_a, base_b, length_b);
        }
    }

    fn merge_low(&mut self, base_a: i64, length_a: i64, base_b: i64, length_b: i64) {
        let (mut la, mut lb) = (length_a, length_b);
        let temp = self.work[base_a as usize..(base_a + la) as usize].to_vec();
        let mut dest = base_a;
        let mut cursor_temp = 0;
        let mut cursor_b = base_b;
        let first = self.get(cursor_b);
        self.put(dest, first);
        dest += 1;
        cursor_b += 1;
        let exit = 'run: {
            lb -= 1;
            if lb == 0 {
                break 'run Exit::Succeed;
            }
            if la == 1 {
                break 'run Exit::CopyRest;
            }
            let mut min_gallop = self.min_gallop;
            loop {
                let mut wins_a = 0;
                let mut wins_b = 0;
                loop {
                    let result = order(
                        &mut self.compare,
                        self.work[cursor_b as usize],
                        temp[cursor_temp as usize],
                    );
                    if result < 0.0 {
                        let moved = self.get(cursor_b);
                        self.put(dest, moved);
                        dest += 1;
                        cursor_b += 1;
                        wins_b += 1;
                        lb -= 1;
                        wins_a = 0;
                        if lb == 0 {
                            break 'run Exit::Succeed;
                        }
                        if wins_b >= min_gallop {
                            break;
                        }
                    } else {
                        self.put(dest, temp[cursor_temp as usize]);
                        dest += 1;
                        cursor_temp += 1;
                        wins_a += 1;
                        la -= 1;
                        wins_b = 0;
                        if la == 1 {
                            break 'run Exit::CopyRest;
                        }
                        if wins_a >= min_gallop {
                            break;
                        }
                    }
                }
                min_gallop += 1;
                let mut first_pass = true;
                while wins_a >= MIN_GALLOP_WINS || wins_b >= MIN_GALLOP_WINS || first_pass {
                    first_pass = false;
                    min_gallop = (min_gallop - 1).max(1);
                    self.min_gallop = min_gallop;
                    let key = self.get(cursor_b);
                    wins_a = gallop_right(&mut self.compare, &temp, key, cursor_temp, la, 0);
                    if wins_a > 0 {
                        self.copy_in(&temp, cursor_temp, wins_a, dest);
                        dest += wins_a;
                        cursor_temp += wins_a;
                        la -= wins_a;
                        if la == 1 {
                            break 'run Exit::CopyRest;
                        }
                        if la == 0 {
                            break 'run Exit::Succeed;
                        }
                    }
                    let moved = self.get(cursor_b);
                    self.put(dest, moved);
                    dest += 1;
                    cursor_b += 1;
                    lb -= 1;
                    if lb == 0 {
                        break 'run Exit::Succeed;
                    }
                    wins_b = gallop_left(
                        &mut self.compare,
                        &self.work,
                        temp[cursor_temp as usize],
                        cursor_b,
                        lb,
                        0,
                    );
                    if wins_b > 0 {
                        self.copy_within(cursor_b, wins_b, dest);
                        dest += wins_b;
                        cursor_b += wins_b;
                        lb -= wins_b;
                        if lb == 0 {
                            break 'run Exit::Succeed;
                        }
                    }
                    self.put(dest, temp[cursor_temp as usize]);
                    dest += 1;
                    cursor_temp += 1;
                    la -= 1;
                    if la == 1 {
                        break 'run Exit::CopyRest;
                    }
                }
                min_gallop += 1;
                self.min_gallop = min_gallop;
            }
        };
        match exit {
            Exit::Succeed => {
                if la > 0 {
                    self.copy_in(&temp, cursor_temp, la, dest);
                }
            }
            Exit::CopyRest => {
                self.copy_within(cursor_b, lb, dest);
                self.put(dest + lb, temp[cursor_temp as usize]);
            }
        }
    }

    fn merge_high(&mut self, base_a: i64, length_a: i64, base_b: i64, length_b: i64) {
        let (mut la, mut lb) = (length_a, length_b);
        let temp = self.work[base_b as usize..(base_b + lb) as usize].to_vec();
        let mut dest = base_b + lb - 1;
        let mut cursor_temp = lb - 1;
        let mut cursor_a = base_a + la - 1;
        let last = self.get(cursor_a);
        self.put(dest, last);
        dest -= 1;
        cursor_a -= 1;
        let exit = 'run: {
            la -= 1;
            if la == 0 {
                break 'run Exit::Succeed;
            }
            if lb == 1 {
                break 'run Exit::CopyRest;
            }
            let mut min_gallop = self.min_gallop;
            loop {
                let mut wins_a = 0;
                let mut wins_b = 0;
                loop {
                    let result = order(
                        &mut self.compare,
                        temp[cursor_temp as usize],
                        self.work[cursor_a as usize],
                    );
                    if result < 0.0 {
                        let moved = self.get(cursor_a);
                        self.put(dest, moved);
                        dest -= 1;
                        cursor_a -= 1;
                        wins_a += 1;
                        la -= 1;
                        wins_b = 0;
                        if la == 0 {
                            break 'run Exit::Succeed;
                        }
                        if wins_a >= min_gallop {
                            break;
                        }
                    } else {
                        self.put(dest, temp[cursor_temp as usize]);
                        dest -= 1;
                        cursor_temp -= 1;
                        wins_b += 1;
                        lb -= 1;
                        wins_a = 0;
                        if lb == 1 {
                            break 'run Exit::CopyRest;
                        }
                        if wins_b >= min_gallop {
                            break;
                        }
                    }
                }
                min_gallop += 1;
                let mut first_pass = true;
                while wins_a >= MIN_GALLOP_WINS || wins_b >= MIN_GALLOP_WINS || first_pass {
                    first_pass = false;
                    min_gallop = (min_gallop - 1).max(1);
                    self.min_gallop = min_gallop;
                    let k = gallop_right(
                        &mut self.compare,
                        &self.work,
                        temp[cursor_temp as usize],
                        base_a,
                        la,
                        la - 1,
                    );
                    wins_a = la - k;
                    if wins_a > 0 {
                        dest -= wins_a;
                        cursor_a -= wins_a;
                        self.copy_within(cursor_a + 1, wins_a, dest + 1);
                        la -= wins_a;
                        if la == 0 {
                            break 'run Exit::Succeed;
                        }
                    }
                    self.put(dest, temp[cursor_temp as usize]);
                    dest -= 1;
                    cursor_temp -= 1;
                    lb -= 1;
                    if lb == 1 {
                        break 'run Exit::CopyRest;
                    }
                    let key = self.get(cursor_a);
                    let k = gallop_left(&mut self.compare, &temp, key, 0, lb, lb - 1);
                    wins_b = lb - k;
                    if wins_b > 0 {
                        dest -= wins_b;
                        cursor_temp -= wins_b;
                        self.copy_in(&temp, cursor_temp + 1, wins_b, dest + 1);
                        lb -= wins_b;
                        if lb == 1 {
                            break 'run Exit::CopyRest;
                        }
                        if lb == 0 {
                            break 'run Exit::Succeed;
                        }
                    }
                    let moved = self.get(cursor_a);
                    self.put(dest, moved);
                    dest -= 1;
                    cursor_a -= 1;
                    la -= 1;
                    if la == 0 {
                        break 'run Exit::Succeed;
                    }
                }
                min_gallop += 1;
                self.min_gallop = min_gallop;
            }
        };
        match exit {
            Exit::Succeed => {
                if lb > 0 {
                    self.copy_in(&temp, 0, lb, dest - (lb - 1));
                }
            }
            Exit::CopyRest => {
                dest -= la;
                cursor_a -= la;
                self.copy_within(cursor_a + 1, la, dest + 1);
                self.put(dest, temp[cursor_temp as usize]);
            }
        }
    }

    fn sort(&mut self) {
        let length = self.work.len() as i64;
        if length < 2 {
            return;
        }
        let min_run = min_run_length(length);
        let mut low = 0;
        let mut remaining = length;
        while remaining != 0 {
            let mut run = self.count_and_make_run(low, low + remaining);
            if run < min_run {
                let forced = min_run.min(remaining);
                self.binary_insertion_sort(low, low + run, low + forced);
                run = forced;
            }
            self.runs.push((low, run));
            self.merge_collapse();
            low += run;
            remaining -= run;
        }
        self.merge_force_collapse();
    }
}

fn min_run_length(mut n: i64) -> i64 {
    let mut carry = 0;
    while n >= 64 {
        carry |= n & 1;
        n >>= 1;
    }
    n + carry
}

/// Sorts `items` as `items.sort(compare)` does in V8. `compare` is a JS comparator's number:
/// negative puts the first argument first, NaN counts as 0.
pub fn js_sort_by<T>(items: &mut [T], mut compare: impl FnMut(&T, &T) -> f64) {
    let mut sorter = Sorter {
        work: (0..items.len()).collect(),
        compare: |a: usize, b: usize| compare(&items[a], &items[b]),
        min_gallop: MIN_GALLOP_WINS,
        runs: Vec::new(),
    };
    sorter.sort();
    let sorted = sorter.work;
    for index in 0..sorted.len() {
        let mut from = sorted[index];
        while from < index {
            from = sorted[from];
        }
        items.swap(index, from);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn number(value: &serde_json::Value) -> f64 {
        match value.as_str() {
            Some("NaN") => f64::NAN,
            Some("Infinity") => f64::INFINITY,
            Some("-Infinity") => f64::NEG_INFINITY,
            _ => value.as_f64().expect("a number"),
        }
    }

    fn comparator(name: &str) -> fn(f64, f64) -> f64 {
        match name {
            "desc" => |a, b| b - a,
            "asc" => |a, b| a - b,
            "sign" => |a, b| {
                if a < b {
                    -1.0
                } else if a > b {
                    1.0
                } else {
                    0.0
                }
            },
            other => panic!("no comparator {other}"),
        }
    }

    #[test]
    fn sorting_matches_node_for_every_length_shape_and_comparator() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/golden/js-sort.json");
        let source = std::fs::read_to_string(path).expect("the fixture");
        let fixture: serde_json::Value = serde_json::from_str(&source).expect("json");
        let cases = fixture["cases"].as_array().expect("cases");
        assert!(cases.len() > 900);
        for case in cases {
            let values: Vec<f64> = case["values"]
                .as_array()
                .expect("values")
                .iter()
                .map(number)
                .collect();
            let expected: Vec<usize> = case["order"]
                .as_array()
                .expect("order")
                .iter()
                .map(|index| index.as_u64().expect("index") as usize)
                .collect();
            let compare = comparator(case["compare"].as_str().expect("compare"));
            let mut indexes: Vec<usize> = (0..values.len()).collect();
            js_sort_by(&mut indexes, |&a, &b| compare(values[a], values[b]));
            assert_eq!(
                indexes,
                expected,
                "{} {} length {}",
                case["shape"],
                case["compare"],
                values.len()
            );
        }
    }

    #[test]
    fn a_comparator_that_makes_no_sense_never_panics() {
        let mut seed = 12345_u64;
        let mut next = move || {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (seed >> 33) as u32
        };
        for length in (0..140).chain([300, 1000]) {
            for _ in 0..6 {
                let mut items: Vec<usize> = (0..length).collect();
                js_sort_by(&mut items, |_, _| match next() % 5 {
                    0 => f64::NAN,
                    1 => -1.0,
                    2 => 1.0,
                    3 => 0.0,
                    _ => f64::NEG_INFINITY,
                });
                items.sort_unstable();
                assert_eq!(items, (0..length).collect::<Vec<_>>(), "a permutation");
            }
        }
    }

    #[test]
    fn nan_keys_leave_a_stable_order_when_every_comparison_is_nan() {
        let mut items = [3, 1, 2];
        js_sort_by(&mut items, |_, _| f64::NAN);
        assert_eq!(items, [3, 1, 2]);
    }

    mod props {
        use super::*;
        use proptest::prelude::*;

        /// Keys in ascending and descending runs of every length, so the sort's run finding,
        /// merging and galloping all take part.
        fn keys() -> impl Strategy<Value = Vec<i32>> {
            let run = (
                any::<bool>(),
                0i32..40,
                prop::collection::vec(0i32..4, 0..120),
            )
                .prop_map(|(descending, start, steps)| {
                    let mut key = start;
                    let mut run: Vec<i32> = steps
                        .iter()
                        .map(|step| {
                            key += step;
                            key
                        })
                        .collect();
                    if descending {
                        run.reverse();
                    }
                    run
                });
            prop_oneof![
                prop::collection::vec(run, 0..16).prop_map(|runs| runs.concat()),
                prop::collection::vec(0i32..8, 0..1500),
            ]
        }

        proptest! {
            #[test]
            fn a_consistent_comparator_sorts_stably(keys in keys()) {
                let mut tagged: Vec<(i32, usize)> = keys.iter().copied().zip(0..).collect();
                let mut stable = tagged.clone();
                stable.sort_by_key(|&(key, _)| key);
                js_sort_by(&mut tagged, |a, b| f64::from(a.0) - f64::from(b.0));
                prop_assert_eq!(tagged, stable);
            }
        }
    }
}
