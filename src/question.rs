use std::collections::{BTreeSet, HashSet};

use serde_json::{Map, Value};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnswerFormat {
    Array,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuestionOption {
    pub label: String,
    pub description: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuestionItem {
    pub answer_format: Option<AnswerFormat>,
    pub answer_key: Option<String>,
    pub question: String,
    pub description: Option<String>,
    pub header: String,
    pub options: Vec<QuestionOption>,
    pub multi_select: bool,
    pub multiline: bool,
    pub allow_other: bool,
    pub allow_empty: bool,
    pub placeholder: Option<String>,
    pub dismiss_label: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuestionForm {
    pub questions: Vec<QuestionItem>,
}

fn read_optional_string(obj: &Map<String, Value>, key: &str) -> Option<String> {
    obj.get(key).and_then(Value::as_str).map(str::to_owned)
}

impl QuestionForm {
    /// Parse `input.questions` with the exact semantics of ait's
    /// `parseQuestionFormQuestions`. Returns `None` if the payload is missing,
    /// empty, or contains any malformed question/option fields so the UI can
    /// safely fall back to a plain permission bar.
    pub fn parse(input: &Value) -> Option<Self> {
        let obj = input.as_object()?;
        let raw_questions = obj.get("questions")?.as_array()?;
        let mut questions = Vec::with_capacity(raw_questions.len());
        for item in raw_questions {
            let q = item.as_object()?;
            let question = q.get("question")?.as_str()?.to_owned();
            let header = q.get("header")?.as_str()?.to_owned();
            let raw_options = q.get("options")?.as_array()?;
            let mut options = Vec::with_capacity(raw_options.len());
            for opt in raw_options {
                let o = opt.as_object()?;
                let label = o.get("label")?.as_str()?.to_owned();
                let description = read_optional_string(o, "description");
                options.push(QuestionOption { label, description });
            }
            let is_array = q.get("answerFormat").and_then(Value::as_str) == Some("array");
            let (answer_format, answer_key) = if is_array {
                (Some(AnswerFormat::Array), read_optional_string(q, "answerKey"))
            } else {
                (None, None)
            };
            let multi_select = q.get("multiSelect").and_then(Value::as_bool) == Some(true);
            let multiline = q.get("multiline").and_then(Value::as_bool) == Some(true);
            let allow_other = q.get("allowOther").and_then(Value::as_bool) == Some(true)
                || q.get("isOther").and_then(Value::as_bool) == Some(true);
            let allow_empty = q.get("allowEmpty").and_then(Value::as_bool) == Some(true);
            questions.push(QuestionItem {
                answer_format,
                answer_key,
                question,
                description: read_optional_string(q, "description"),
                header,
                options,
                multi_select,
                multiline,
                allow_other,
                allow_empty,
                placeholder: read_optional_string(q, "placeholder"),
                dismiss_label: read_optional_string(q, "dismissLabel"),
            });
        }
        if questions.is_empty() {
            return None;
        }
        Some(Self { questions })
    }

    pub fn all_answered<S: AsRef<str>>(
        &self,
        selections: &[BTreeSet<usize>],
        other_texts: &[S],
    ) -> bool {
        self.questions.iter().enumerate().all(|(idx, q)| {
            let selected = selections.get(idx);
            let other = other_texts.get(idx).map(AsRef::as_ref).unwrap_or("");
            q.is_answered(selected, other)
        })
    }

    pub fn build_answers<S: AsRef<str>>(
        &self,
        selections: &[BTreeSet<usize>],
        other_texts: &[S],
    ) -> Map<String, Value> {
        let mut answers = Map::new();
        for (idx, q) in self.questions.iter().enumerate() {
            let selected = selections.get(idx);
            let other_text = other_texts
                .get(idx)
                .map(|s| s.as_ref().trim())
                .unwrap_or("");

            if q.answer_format == Some(AnswerFormat::Array) {
                let mut items: Vec<Value> = Vec::new();
                let mut seen: HashSet<String> = HashSet::new();
                if let Some(selected) = selected {
                    for &opt_idx in selected {
                        if let Some(opt) = q.options.get(opt_idx)
                            && seen.insert(opt.label.clone())
                        {
                            items.push(Value::String(opt.label.clone()));
                        }
                    }
                }
                if !other_text.is_empty() && seen.insert(other_text.to_owned()) {
                    items.push(Value::String(other_text.to_owned()));
                }
                let key = q.answer_key.as_deref().unwrap_or(&q.header).to_owned();
                answers.insert(key, Value::Array(items));
                continue;
            }

            if q.shows_text_input() {
                if !other_text.is_empty() {
                    answers.insert(q.header.clone(), Value::String(other_text.to_owned()));
                    continue;
                }
                if q.allow_empty && q.options.is_empty() {
                    answers.insert(q.header.clone(), Value::String(String::new()));
                    continue;
                }
            }

            if let Some(selected) = selected
                && !selected.is_empty()
            {
                let labels: Vec<&str> = selected
                    .iter()
                    .filter_map(|&opt_idx| q.options.get(opt_idx).map(|opt| opt.label.as_str()))
                    .collect();
                if !labels.is_empty() {
                    answers.insert(q.header.clone(), Value::String(labels.join(", ")));
                }
            }
        }
        answers
    }

    /// Build empty answers for dismiss-as-skip when `should_submit_empty_on_dismiss`
    /// is true, ignoring any partially typed draft.
    pub fn build_empty_answers(&self) -> Map<String, Value> {
        let empty_selections: Vec<BTreeSet<usize>> = Vec::new();
        let empty_texts: Vec<&str> = Vec::new();
        self.build_answers(&empty_selections, &empty_texts)
    }

    pub fn should_submit_empty_on_dismiss(&self) -> bool {
        !self.questions.is_empty()
            && self
                .questions
                .iter()
                .all(|q| q.allow_empty && q.options.is_empty())
    }

    pub fn resolve_dismiss_label<'a>(&'a self, fallback: &'a str) -> &'a str {
        self.questions
            .iter()
            .find_map(|q| q.dismiss_label.as_deref().filter(|s| !s.is_empty()))
            .unwrap_or(fallback)
    }

    /// Preserve all existing fields of `original_input` and write/overwrite
    /// `answers`.
    pub fn build_updated_input(original_input: &Value, answers: Map<String, Value>) -> Value {
        let mut map = original_input.as_object().cloned().unwrap_or_default();
        map.insert("answers".to_owned(), Value::Object(answers));
        Value::Object(map)
    }
}

impl QuestionItem {
    pub fn shows_text_input(&self) -> bool {
        self.options.is_empty() || self.allow_other
    }

    pub fn keeps_other_with_selection(&self) -> bool {
        self.multi_select && self.answer_format == Some(AnswerFormat::Array)
    }

    pub fn is_answered(&self, selected: Option<&BTreeSet<usize>>, other_text: &str) -> bool {
        if selected.is_some_and(|set| !set.is_empty()) {
            return true;
        }
        if !self.shows_text_input() {
            return false;
        }
        if !other_text.trim().is_empty() {
            return true;
        }
        self.allow_empty
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn set(indices: &[usize]) -> BTreeSet<usize> {
        indices.iter().copied().collect()
    }

    #[test]
    fn keeps_explicit_multiline_editor_text() {
        let form = QuestionForm::parse(&json!({
            "questions": [{
                "header": "Plan",
                "question": "Edit the plan",
                "options": [],
                "allowOther": true,
                "multiline": true
            }]
        }))
        .expect("should parse");
        assert!(form.questions[0].multiline);
        assert_eq!(
            Value::Object(form.build_answers(&[], &["First line\nSecond line"])),
            json!({ "Plan": "First line\nSecond line" })
        );
    }

    #[test]
    fn treats_optional_input_prompts_as_skippable_empty_answers() {
        let form = QuestionForm::parse(&json!({
            "questions": [{
                "question": "Optional comment?",
                "header": "Response",
                "options": [],
                "multiSelect": false,
                "placeholder": "Optional comment (press Enter to skip)...",
                "allowEmpty": true,
                "dismissLabel": "Skip"
            }]
        }))
        .expect("should parse");
        assert!(form.all_answered(&[], &[""]));
        assert_eq!(
            Value::Object(form.build_answers(&[], &[""])),
            json!({ "Response": "" })
        );
        assert!(form.should_submit_empty_on_dismiss());
        assert_eq!(form.resolve_dismiss_label("Dismiss"), "Skip");
        // Empty answers for dismiss ignore any draft text.
        assert_eq!(
            Value::Object(form.build_empty_answers()),
            json!({ "Response": "" })
        );
    }

    #[test]
    fn requires_selection_for_option_only_questions() {
        let form = QuestionForm::parse(&json!({
            "questions": [{
                "question": "Pick one",
                "header": "Response",
                "options": [{"label": "A"}, {"label": "B"}],
                "multiSelect": false
            }]
        }))
        .expect("should parse");
        assert!(!form.questions[0].shows_text_input());
        assert!(!form.all_answered(&[], &["freeform"]));
        assert!(form.all_answered(&[set(&[1])], &[""]));
        assert_eq!(
            Value::Object(form.build_answers(&[set(&[1])], &[""])),
            json!({ "Response": "B" })
        );
    }

    #[test]
    fn supports_is_other_and_allow_other() {
        for key in ["isOther", "allowOther"] {
            let form = QuestionForm::parse(&json!({
                "questions": [{
                    "question": "Pick or type",
                    "header": "Response",
                    "options": [{"label": "A"}],
                    key: true,
                    "multiSelect": false
                }]
            }))
            .expect("should parse");
            assert!(form.questions[0].shows_text_input());
            assert!(!form.questions[0].keeps_other_with_selection());
            assert!(form.all_answered(&[], &["custom"]));
            assert_eq!(
                Value::Object(form.build_answers(&[], &["custom"])),
                json!({ "Response": "custom" })
            );
        }
    }

    #[test]
    fn array_format_dedupes_case_sensitively_and_preserves_commas() {
        let form = QuestionForm::parse(&json!({
            "questions": [{
                "question": "Choose a test answer",
                "header": "Answer",
                "answerKey": "answer",
                "options": [{"label": "Alpha, beta"}, {"label": "Gamma"}],
                "multiSelect": true,
                "allowOther": true,
                "answerFormat": "array"
            }]
        }))
        .expect("should parse");
        assert!(form.questions[0].keeps_other_with_selection());
        assert_eq!(
            Value::Object(form.build_answers(&[set(&[0, 1])], &[" Alpha, beta "])),
            json!({ "answer": ["Alpha, beta", "Gamma"] })
        );
        assert_eq!(
            Value::Object(form.build_answers(&[set(&[0])], &["alpha, beta"])),
            json!({ "answer": ["Alpha, beta", "alpha, beta"] })
        );
        assert_eq!(
            Value::Object(form.build_answers(&[set(&[0, 1])], &["Windows"])),
            json!({ "answer": ["Alpha, beta", "Gamma", "Windows"] })
        );
    }

    #[test]
    fn answer_key_only_applies_when_answer_format_is_array() {
        // OMP write-approval includes `answerKey: "value"` without `answerFormat: "array"`,
        // so the answer key must remain `header` ("Write /tmp/probe.html"), not "value".
        let form = QuestionForm::parse(&json!({
            "questions": [{
                "header": "Write /tmp/probe.html",
                "question": "Write /tmp/probe.html",
                "answerKey": "value",
                "options": [
                    {"label": "Approve", "description": "Allow this write once"},
                    {"label": "Deny", "description": "Reject this write"}
                ],
                "multiSelect": false,
                "allowOther": false
            }]
        }))
        .expect("should parse");
        assert_eq!(form.questions[0].answer_format, None);
        assert_eq!(form.questions[0].answer_key, None);
        assert_eq!(
            Value::Object(form.build_answers(&[set(&[0])], &[""])),
            json!({ "Write /tmp/probe.html": "Approve" })
        );
    }

    #[test]
    fn non_array_multi_select_joins_labels_with_comma_space() {
        let form = QuestionForm::parse(&json!({
            "questions": [{
                "header": "Features",
                "question": "Which features?",
                "options": [{"label": "Auth"}, {"label": "Search"}, {"label": "Billing"}],
                "multiSelect": true,
                "allowOther": false
            }]
        }))
        .expect("should parse");
        assert!(!form.questions[0].keeps_other_with_selection());
        assert_eq!(
            Value::Object(form.build_answers(&[set(&[2, 0])], &[""])),
            json!({ "Features": "Auth, Billing" })
        );
    }

    #[test]
    fn parse_returns_none_for_invalid_or_empty_payloads() {
        assert!(QuestionForm::parse(&json!(null)).is_none());
        assert!(QuestionForm::parse(&json!({})).is_none());
        assert!(QuestionForm::parse(&json!({"questions": []})).is_none());
        assert!(QuestionForm::parse(&json!({"questions": "nope"})).is_none());
        assert!(
            QuestionForm::parse(&json!({"questions": [{"header": "H", "options": []}]})).is_none()
        );
        assert!(
            QuestionForm::parse(&json!({"questions": [{"question": "Q", "options": []}]})).is_none()
        );
        assert!(
            QuestionForm::parse(&json!({"questions": [{"header": "H", "question": "Q"}]})).is_none()
        );
        assert!(
            QuestionForm::parse(&json!({
                "questions": [{"header": "H", "question": "Q", "options": [{}]}]
            }))
            .is_none()
        );
    }

    #[test]
    fn build_updated_input_preserves_original_fields() {
        let original = json!({
            "questions": [{"header": "Color", "question": "Which?", "options": []}],
            "extraMeta": 42
        });
        let form = QuestionForm::parse(&original).expect("should parse");
        let answers = form.build_answers(&[], &["Blue"]);
        let updated = QuestionForm::build_updated_input(&original, answers);
        assert_eq!(updated["extraMeta"], json!(42));
        assert_eq!(updated["questions"], original["questions"]);
        assert_eq!(updated["answers"], json!({"Color": "Blue"}));
    }

    #[test]
    fn covers_provider_shapes_omp_claude_codex_antigravity() {
        // 1. OMP structured ask (array + answerKey + multiSelect)
        let omp_ask = QuestionForm::parse(&json!({
            "questions": [
                {
                    "answerKey": "db",
                    "header": "Database",
                    "question": "Which database?",
                    "options": [{"label": "A,B"}, {"label": "C"}],
                    "multiSelect": false,
                    "allowOther": true,
                    "answerFormat": "array"
                },
                {
                    "answerKey": "features",
                    "header": "Features",
                    "question": "Which features?",
                    "options": [{"label": "Auth"}, {"label": "Search"}],
                    "multiSelect": true,
                    "allowOther": true,
                    "answerFormat": "array"
                }
            ]
        }))
        .expect("omp ask");
        assert_eq!(
            Value::Object(omp_ask.build_answers(&[set(&[0]), set(&[0, 1])], &["", ""])),
            json!({"db": ["A,B"], "features": ["Auth", "Search"]})
        );

        // 2. OMP ask form (mixed options + free-text array + allowEmpty)
        let omp_form = QuestionForm::parse(&json!({
            "questions": [
                {
                    "answerKey": "colour",
                    "header": "Colour",
                    "question": "Which colour?",
                    "description": "Set up demo.",
                    "options": [{"label": "Red", "description": "Recommended"}, {"label": "Blue"}],
                    "multiSelect": false,
                    "allowOther": true,
                    "answerFormat": "array",
                    "allowEmpty": true
                },
                {
                    "answerKey": "project",
                    "header": "Project",
                    "question": "Project name",
                    "options": [],
                    "multiSelect": false,
                    "allowOther": false,
                    "answerFormat": "array",
                    "placeholder": "demo",
                    "allowEmpty": true
                }
            ]
        }))
        .expect("omp form");
        assert!(!omp_form.should_submit_empty_on_dismiss());
        assert_eq!(
            Value::Object(omp_form.build_answers(&[set(&[1]), set(&[])], &["", "Ada"])),
            json!({"colour": ["Blue"], "project": ["Ada"]})
        );

        // 3. Claude AskUserQuestion
        let claude = QuestionForm::parse(&json!({
            "questions": [{
                "header": "Color",
                "question": "Which color?",
                "options": [{"label": "Red"}, {"label": "Green"}],
                "multiSelect": false,
                "allowOther": true
            }]
        }))
        .expect("claude");
        assert_eq!(
            Value::Object(claude.build_answers(&[set(&[1])], &[""])),
            json!({"Color": "Green"})
        );

        // 4. Codex / Antigravity ACP question with id + header + question + options
        let codex = QuestionForm::parse(&json!({
            "questions": [{
                "id": "choice",
                "header": "Choice",
                "question": "Choose a target",
                "options": [{"label": "Local"}, {"label": "Remote"}],
                "multiSelect": false,
                "allowOther": false
            }]
        }))
        .expect("codex");
        assert_eq!(
            Value::Object(codex.build_answers(&[set(&[0])], &[""])),
            json!({"Choice": "Local"})
        );
    }
}
