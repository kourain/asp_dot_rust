//! `#[derive(Validate)]` checks the fields of a DTO. `validate` is also the attribute macro of action parameters here.
use asp_dot_rust::prelude::*;
use serde::{Deserialize, de::DeserializeOwned};

/// A rule of the application.
trait EmailRule {
    fn email(value: &str, field: &str, domain: &str) -> Result<(), ValidationError> {
        if value.ends_with(domain) {
            Ok(())
        } else {
            Err(ValidationError::new(field, format!("must end with {domain}")))
        }
    }
}
impl EmailRule for ControllerActionFieldValidate {}

const MAX_AGE: u32 = 150;

#[derive(Deserialize, Validate)]
#[serde(rename_all = "camelCase")]
#[validate(custom = passwords_match)]
struct NewUser {
    #[validate(length(1, 8), email("@a.b"))]
    user_name: String,
    #[validate(range(min = 18, max = MAX_AGE))]
    age: u32,
    #[validate(length(min = 2))]
    nick_name: Option<String>,
    #[serde(rename = "pass-word")]
    #[validate(length(min = 3))]
    password: String,
    repeat_password: String,
    #[validate(nested)]
    home_address: Address,
    #[validate(nested)]
    #[serde(default)]
    other_addresses: Option<Vec<Address>>,
    #[validate(nested)]
    friend: Option<Box<Friend>>,
    #[serde(flatten)]
    #[validate(nested)]
    score: Score,
}

fn passwords_match(user: &NewUser) -> Result<(), ValidationError> {
    if user.password == user.repeat_password {
        Ok(())
    } else {
        Err(ValidationError::new("", "the passwords differ"))
    }
}

#[derive(Deserialize, Validate)]
struct Address {
    #[validate(length(5))]
    zip: String,
}

#[derive(Deserialize, Validate)]
struct Friend {
    #[validate(max(3))]
    r#type: u8,
    #[validate(nested)]
    friend: Option<Box<Friend>>,
}

#[derive(Deserialize, Validate)]
struct Score {
    #[validate(min(0.5))]
    #[validate(max(9.5))]
    points: f64,
}

#[derive(Validate)]
struct Page<T: Validate> {
    #[validate(nested)]
    items: Vec<T>,
}

mod explicit_import {
    use asp_dot_rust::controller::{Validate, validate};

    #[derive(Validate)]
    pub struct Name {
        #[validate(length(2))]
        pub name: String,
    }

    // `validate` is the attribute macro of action parameters, imported by its own name.
    #[allow(unused_imports)]
    use validate as _;
}

fn errors<T: DeserializeOwned + Validate>(json: &str) -> String {
    let mut model_state = ModelState::default();
    model_state.check(serde_json::from_str::<T>(json).unwrap().validate());
    serde_json::to_string(&model_state).unwrap()
}

#[test]
fn a_valid_model_has_no_errors() {
    let valid = r#"{"userName":"ab@a.b","age":18,"pass-word":"abc","repeatPassword":"abc","homeAddress":{"zip":"12345"},"points":0.5}"#;
    assert_eq!(errors::<NewUser>(valid), "{}");
}

#[test]
fn every_broken_rule_names_the_field_of_the_client() {
    let invalid = r#"{"userName":"abcdefghi","age":151,"nickName":"x","pass-word":"ab","repeatPassword":"","homeAddress":{"zip":"1"},
        "otherAddresses":[{"zip":"12345"},{"zip":""}],"friend":{"type":1,"friend":{"type":4}},"points":10}"#;
    let expected = concat!(
        r#"{"userName":["length must be between 1 and 8","must end with @a.b"],"age":["value must be between 18 and 150"],"#,
        r#""nickName":["length must be at least 2"],"pass-word":["length must be at least 3"],"homeAddress.zip":["length must be exactly 5"],"#,
        r#""otherAddresses[1].zip":["length must be exactly 5"],"friend.friend.type":["value must be at most 3"],"#,
        r#""points":["value must be at most 9.5"],"":["the passwords differ"]}"#
    );
    assert_eq!(errors::<NewUser>(invalid), expected);
}

#[test]
fn generic_models_and_explicit_imports_work() {
    let name = |name: &str| explicit_import::Name { name: name.into() };
    let page = Page { items: vec![name("ab"), name("abc")] };
    assert_eq!(page.validate().unwrap_err().field, "items[1].name");
}

macro_rules! rename_all {
    ($($rule:literal => $name:literal),*) => {$({
        #[derive(Deserialize, Validate)]
        #[serde(rename_all = $rule)]
        struct Model {
            #[validate(length(1))]
            two_words: String,
        }
        // serde reads the same name that the error has.
        assert_eq!(errors::<Model>(&format!(r#"{{"{}":""}}"#, $name)), format!(r#"{{"{}":["length must be exactly 1"]}}"#, $name));
    })*};
}

#[test]
fn rename_all_matches_serde() {
    rename_all!("lowercase" => "two_words", "UPPERCASE" => "TWO_WORDS", "PascalCase" => "TwoWords", "camelCase" => "twoWords", "snake_case" => "two_words",
        "SCREAMING_SNAKE_CASE" => "TWO_WORDS", "kebab-case" => "two-words", "SCREAMING-KEBAB-CASE" => "TWO-WORDS");
}
