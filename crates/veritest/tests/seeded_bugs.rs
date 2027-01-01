use std::collections::{BTreeMap, BTreeSet};

use veritest::{check_model, check_property, Arbitrary, ModelCheckConfig, ModelOutcome};

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct CounterState {
    value: u8,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum CounterAction {
    Inc,
    Reset,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct PrivilegeState {
    subject: u8,
    object: u8,
    effective: u8,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum PrivilegeAction {
    SetSubject(u8),
    SetObject(u8),
    Sync,
}

#[derive(Arbitrary, Clone, Debug, PartialEq, Eq)]
struct Record {
    id: u8,
    label: String,
    values: Vec<u8>,
}

fn model_config(name: &'static str, max_states: usize, max_depth: usize) -> ModelCheckConfig {
    ModelCheckConfig {
        name,
        max_states,
        max_depth,
        seed: 0,
        invariant_expr: "seeded invariant",
        invariant_file: "tests/seeded_bugs.rs",
        invariant_line: 1,
        invariant_column: 1,
    }
}

fn counter_detected(buggy: bool) -> bool {
    let outcome = check_model(
        model_config("seeded_counter", 100, 16),
        || CounterState { value: 0 },
        || vec![CounterAction::Inc, CounterAction::Reset],
        move |state, action| match action {
            CounterAction::Reset => Some(CounterState { value: 0 }),
            CounterAction::Inc if buggy || state.value < 3 => Some(CounterState {
                value: state.value + 1,
            }),
            CounterAction::Inc => None,
        },
        |state| state.value <= 3,
    );
    matches!(outcome, ModelOutcome::Failed(_))
}

fn privilege_detected(buggy: bool) -> bool {
    let outcome = check_model(
        model_config("seeded_privilege", 500, 16),
        || PrivilegeState {
            subject: 0b111,
            object: 0b111,
            effective: 0b111,
        },
        || {
            vec![
                PrivilegeAction::SetSubject(0b001),
                PrivilegeAction::SetObject(0b010),
                PrivilegeAction::Sync,
            ]
        },
        move |state, action| {
            let mut next = state.clone();
            match action {
                PrivilegeAction::SetSubject(mask) => {
                    next.subject = *mask;
                    if !buggy {
                        next.effective = next.subject & next.object;
                    }
                }
                PrivilegeAction::SetObject(mask) => {
                    next.object = *mask;
                    if !buggy {
                        next.effective = next.subject & next.object;
                    }
                }
                PrivilegeAction::Sync => {
                    next.effective = if buggy {
                        next.subject | next.object
                    } else {
                        next.subject & next.object
                    };
                }
            }
            Some(next)
        },
        |state| (state.effective & !state.subject) == 0 && (state.effective & !state.object) == 0,
    );
    matches!(outcome, ModelOutcome::Failed(_))
}

fn overflow_detected(buggy: bool) -> bool {
    let failure = check_property(
        "seeded_overflow",
        256,
        0x0F0F_1234_5678_9ABC,
        move |pair: (u8, u8)| {
            let (a, b) = pair;
            let actual = if buggy {
                Some(a.wrapping_add(b))
            } else {
                a.checked_add(b)
            };
            assert_eq!(
                actual,
                a.checked_add(b),
                "addition result for {a} + {b} must saturate to None on overflow"
            );
        },
    );
    failure.is_some()
}

fn off_by_one_detected(buggy: bool) -> bool {
    let failure = check_property(
        "seeded_off_by_one",
        64,
        0x1111_2222_3333_4444,
        move |n: u8| {
            let actual = if buggy {
                (0..=n).count()
            } else {
                (0..n).count()
            };
            assert_eq!(actual, usize::from(n), "prefix length for n={n}");
        },
    );
    failure.is_some()
}

fn serialize_record(record: &Record, buggy: bool) -> Vec<u8> {
    let mut out = Vec::new();
    let id = if buggy { record.id & 0x7f } else { record.id };
    out.push(id);
    out.extend_from_slice(&(record.label.len() as u16).to_le_bytes());
    out.extend_from_slice(record.label.as_bytes());
    out.push(record.values.len() as u8);
    out.extend_from_slice(&record.values);
    out
}

fn deserialize_record(bytes: &[u8]) -> Option<Record> {
    let mut cursor = 0usize;
    let id = *bytes.get(cursor)?;
    cursor += 1;
    let label_len = usize::from(u16::from_le_bytes([
        *bytes.get(cursor)?,
        *bytes.get(cursor + 1)?,
    ]));
    cursor += 2;
    let label_end = cursor.checked_add(label_len)?;
    let label = String::from_utf8(bytes.get(cursor..label_end)?.to_vec()).ok()?;
    cursor = label_end;
    let values_len = usize::from(*bytes.get(cursor)?);
    cursor += 1;
    let values_end = cursor.checked_add(values_len)?;
    let values = bytes.get(cursor..values_end)?.to_vec();
    cursor = values_end;
    if cursor != bytes.len() {
        return None;
    }
    Some(Record { id, label, values })
}

fn roundtrip_detected(buggy: bool) -> bool {
    let failure = check_property(
        "seeded_roundtrip",
        128,
        0x2222_3333_4444_5555,
        move |record: Record| {
            let encoded = serialize_record(&record, buggy);
            let decoded = deserialize_record(&encoded);
            assert_eq!(decoded, Some(record), "record must round-trip");
        },
    );
    failure.is_some()
}

fn run_case(case_id: &str) -> bool {
    match case_id {
        "state_machine_counter_clean" => counter_detected(false),
        "state_machine_counter_buggy" => counter_detected(true),
        "privilege_intersection_clean" => privilege_detected(false),
        "privilege_intersection_buggy" => privilege_detected(true),
        "integer_overflow_clean" => overflow_detected(false),
        "integer_overflow_buggy" => overflow_detected(true),
        "off_by_one_clean" => off_by_one_detected(false),
        "off_by_one_buggy" => off_by_one_detected(true),
        "serialization_roundtrip_clean" => roundtrip_detected(false),
        "serialization_roundtrip_buggy" => roundtrip_detected(true),
        other => panic!("unknown seeded-bug case `{other}`"),
    }
}

struct ManifestRow {
    case_id: String,
    category: String,
    variant: String,
    ground_truth: String,
    detector: String,
}

fn parse_manifest() -> Vec<ManifestRow> {
    let manifest = include_str!("seeded_bugs_manifest.tsv");
    let mut rows = Vec::new();
    for (idx, line) in manifest.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        if idx == 0 {
            assert_eq!(
                line,
                "case_id\tcategory\tvariant\tground_truth\tdetector\tdescription"
            );
            continue;
        }
        let columns: Vec<&str> = line.split('\t').collect();
        assert_eq!(columns.len(), 6, "malformed manifest row: {line}");
        rows.push(ManifestRow {
            case_id: columns[0].to_string(),
            category: columns[1].to_string(),
            variant: columns[2].to_string(),
            ground_truth: columns[3].to_string(),
            detector: columns[4].to_string(),
        });
    }
    rows
}

#[test]
fn seeded_bug_suite_matches_ground_truth_and_reports_rates() {
    let rows = parse_manifest();
    let required_categories: BTreeSet<&str> = [
        "state-machine-invariant-regression",
        "privilege-intersection-bypass",
        "integer-overflow",
        "off-by-one",
        "serialization-round-trip",
    ]
    .into_iter()
    .collect();
    let mut categories: BTreeSet<&str> = BTreeSet::new();
    let mut variants_by_category: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    for row in &rows {
        categories.insert(row.category.as_str());
        variants_by_category
            .entry(row.category.as_str())
            .or_default()
            .insert(row.variant.as_str());
        assert_eq!(
            row.ground_truth, row.variant,
            "ground truth must match variant"
        );
        assert!(
            row.detector == "model_check" || row.detector == "property",
            "unknown detector `{}`",
            row.detector
        );
    }
    assert_eq!(categories, required_categories);
    for category in &required_categories {
        let variants = variants_by_category
            .get(category)
            .unwrap_or_else(|| panic!("missing variants for {category}"));
        assert!(
            variants.contains("clean"),
            "{category} needs a clean variant"
        );
        assert!(
            variants.contains("buggy"),
            "{category} needs a buggy variant"
        );
    }

    let mut buggy_total = 0usize;
    let mut buggy_detected = 0usize;
    let mut clean_total = 0usize;
    let mut clean_flagged = 0usize;

    for row in &rows {
        let detected = run_case(&row.case_id);
        let expected_detected = row.ground_truth == "buggy";
        assert_eq!(
            detected, expected_detected,
            "case `{}` ({}, {}) detected={detected}, expected={expected_detected}",
            row.case_id, row.category, row.variant
        );
        if expected_detected {
            buggy_total += 1;
            if detected {
                buggy_detected += 1;
            }
        } else {
            clean_total += 1;
            if detected {
                clean_flagged += 1;
            }
        }
    }

    let detection_rate = buggy_detected as f64 / buggy_total as f64;
    let false_positive_rate = clean_flagged as f64 / clean_total as f64;
    println!(
        "seeded-bug detection rate: {buggy_detected}/{buggy_total} ({:.1}%)",
        detection_rate * 100.0
    );
    println!(
        "false positives on clean variants: {clean_flagged}/{clean_total} ({:.1}%)",
        false_positive_rate * 100.0
    );
    assert!(
        detection_rate >= 0.85,
        "seeded-bug detection rate {:.1}% is below the 85% threshold",
        detection_rate * 100.0
    );
    assert_eq!(
        clean_flagged, 0,
        "clean variants must not be flagged as bugs"
    );
}
