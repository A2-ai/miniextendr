//! Classes that name other classes: the two forms of a parent write one R text,
//! and R finds each class an S7 definition or conversion names.
use miniextendr_api::{ExternalPtr, RSubclass, miniextendr};

miniextendr_api::miniextendr_init!(class_references);

/// Define a class with the attribute and one with the trait, alike but for
/// their names.
macro_rules! both_forms {
    (
        $named:ident, $typed:ident: $parent:ty, ($($attribute:tt)*), ($($silent:tt)*),
        { $($methods:tt)* }
    ) => {
        #[derive(ExternalPtr)]
        pub struct $named(pub f64);

        #[miniextendr($($attribute)*)]
        impl $named { $($methods)* }

        #[derive(ExternalPtr)]
        pub struct $typed(pub f64);

        #[miniextendr($($silent)*)]
        impl $typed { $($methods)* }

        impl RSubclass for $typed {
            type Parent = $parent;
        }
    };
}

// The parents' classes are defined in a module after the children's, under
// other names than their Rust types.
both_forms!(NamedCircle, TypedCircle: parents::Shape, (s7(parent = "Shape")), (s7), {
    pub fn new(radius: f64) -> Self {
        Self(radius)
    }
    pub fn double(&self) -> Self {
        Self(self.0 * 2.0)
    }
});
both_forms!(
    NamedLabel, TypedLabel: parents::Alias,
    (s7(parent = "Shape", parent_args = "kind = 'label'", abstract), internal),
    (s7(parent_args = "kind = 'label'", abstract), internal),
    {
        pub fn length(&self) -> f64 {
            self.0
        }
    }
);
both_forms!(
    NamedDog, TypedDog: parents::Animal,
    (r6(inherit = "Animal", cloneable), class = "NamedDogClass"),
    (r6(cloneable), class = "TypedDogClass"),
    {
        // The parent documents `times`, not `pitch`.
        pub fn new(times: f64) -> Self {
            Self(times)
        }
        pub fn speak(&self, times: f64, pitch: f64) -> f64 {
            self.0 * times * pitch
        }
    }
);
// The one method is the constructor unless another block declares one.
both_forms!(NamedInferred, TypedInferred: parents::Animal, (r6(inherit = "Animal")), (r6), {
    pub fn from_times(times: f64) -> Self {
        Self(times)
    }
});

/// A child whose parent is a child.
#[derive(ExternalPtr)]
pub struct Unit(pub f64);

#[miniextendr(s7)]
impl Unit {
    pub fn new(scale: f64) -> Self {
        Self(scale)
    }
}

impl RSubclass for Unit {
    type Parent = TypedCircle;
}

/// A type of several blocks, none of which names the parent.
#[derive(ExternalPtr)]
pub struct Split(pub f64);

#[miniextendr(r6)]
impl Split {
    pub fn new(times: f64) -> Self {
        Self(times)
    }
}

/// A type with the attribute on one block, naming the parent by its R name.
#[derive(ExternalPtr)]
pub struct Mixed(pub f64);

#[miniextendr(s7(parent = "RShape"))]
impl Mixed {
    pub fn mixed_area(&self) -> f64 {
        self.0
    }
}

#[path = "class_references/blocks.rs"]
mod blocks;
#[path = "class_references/conversions.rs"]
mod conversions;
#[path = "class_references/parents.rs"]
mod parents;
#[path = "class_references/relations.rs"]
mod relations;
#[path = "class_references/temperatures.rs"]
mod temperatures;

/// The R code of the class of `rust_type`, without the source positions and the
/// help pages of generics: two classes with one generic share its page, which
/// the writer puts with the first of them.
fn class_text(wrappers: &str, rust_type: &str) -> String {
    let header = format!("# Generated from Rust impl `{rust_type}` ");
    let mut text = String::new();
    let (mut inside, mut generic_page) = (false, false);
    for line in wrappers.lines() {
        if line.starts_with("# Generated from Rust ") {
            inside = line.starts_with(&header);
        } else if line.starts_with("#' The `") && line.ends_with("()` generic") {
            generic_page = true;
        } else if generic_page {
            generic_page = line != "NULL";
        } else if inside {
            // `# Type::method (file.rs:10:5)`
            let position = line.rfind(" (").filter(|_| line.contains(".rs:"));
            text.push_str(&line[..position.unwrap_or(line.len())]);
            text.push('\n');
        }
    }
    assert!(!text.is_empty(), "no class for `{rust_type}`:\n{wrappers}");
    text
}

/// The wrappers file of this package.
static WRAPPERS: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| {
    let path =
        std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("class-references-wrappers.R");
    miniextendr_api::registry::write_r_wrappers_to_file(path.to_str().unwrap(), None);
    std::fs::read_to_string(&path).unwrap()
});

/// Where the wrappers file defines `class`.
fn defined(class: &str) -> usize {
    ["S7::new_class", "R6::R6Class"]
        .iter()
        .find_map(|new| WRAPPERS.find(&format!("\n{class} <- {new}(")))
        .unwrap_or_else(|| panic!("no `{class}`:\n{}", *WRAPPERS))
}

#[test]
fn both_forms_write_the_same_r_code() {
    let wrappers = &*WRAPPERS;
    assert!(!wrappers.contains("__MX_CLASS"), "{wrappers}");
    assert!(!wrappers.contains("__mx_parent"), "{wrappers}");

    for (name, parent) in [
        (
            "Circle",
            "Circle <- S7::new_class(\"NamedCircle\", parent = RShape,",
        ),
        (
            "Label",
            "Label <- S7::new_class(\"NamedLabel\", parent = RShape,",
        ),
        (
            "Dog",
            "DogClass <- R6::R6Class(\"NamedDogClass\", inherit = RAnimal,",
        ),
        (
            "Inferred",
            "Inferred <- R6::R6Class(\"NamedInferred\", inherit = RAnimal,",
        ),
    ] {
        let named = class_text(wrappers, &format!("Named{name}"));
        let typed = class_text(wrappers, &format!("Typed{name}"));
        assert_eq!(typed.replace("Typed", "Named"), named);
        assert!(named.contains(&format!("Named{parent}")), "{named}");
    }

    // The docs of the parent's method cover the child's `times`.
    let dog = class_text(wrappers, "TypedDog");
    assert!(!dog.contains("@param times"), "{dog}");
    assert!(
        dog.contains("@param pitch (no documentation available)"),
        "{dog}"
    );

    // Every block of a type has the parent, wherever the trait impl is.
    let split = class_text(wrappers, "Split");
    assert!(
        split.contains("Split <- R6::R6Class(\"Split\", inherit = RAnimal,"),
        "{split}"
    );
    assert!(!split.contains("@param times"), "{split}");
    let mixed = class_text(wrappers, "Mixed");
    assert!(
        mixed.contains("Mixed <- S7::new_class(\"Mixed\", parent = RShape,"),
        "{mixed}"
    );

    // R evaluates `parent = ` when it defines an S7 class, and `inherit = `
    // when an R6 class makes an object, so only S7 parents move forward.
    for child in ["NamedCircle", "TypedCircle", "TypedLabel", "Mixed"] {
        assert!(defined("RShape") < defined(child), "{child}");
    }
    assert!(defined("TypedCircle") < defined("Unit"));
    assert!(defined("TypedDogClass") < defined("RAnimal"));
}

/// R evaluates both classes of an `S7::convert()` method when the package loads
/// (#3023), so each registration follows every class. Its section of the help
/// page stays with the class that declares it.
#[test]
fn conversions_follow_every_class() {
    let last_class = WRAPPERS.rfind(" <- S7::new_class(").unwrap();
    for (class, from, to) in [
        // Both ways, with the attribute and with the markers, to a class of a
        // later file.
        ("NamedKelvin", "Celsius", "NamedKelvin"),
        ("NamedKelvin", "NamedKelvin", "Celsius"),
        ("TypedKelvin", "Celsius", "TypedKelvin"),
        ("TypedKelvin", "TypedKelvin", "Celsius"),
        // Two classes that convert to each other.
        ("Hot", "Hot", "Cold"),
        ("Cold", "Cold", "Hot"),
        // A class of another package, and one that isn't compiled.
        ("Adapter", "otherpkg::Thermometer", "Adapter"),
        ("Adapter", "Adapter", "otherpkg::Thermometer"),
        ("Adapter", "Gone", "Adapter"),
    ] {
        let method = format!("S7::`method<-`(S7::convert, list({from}, {to}), value = function(");
        assert_eq!(WRAPPERS.matches(&method).count(), 1, "{method}");
        assert!(WRAPPERS.find(&method) > Some(last_class), "{method}");
        assert!(class_text(&WRAPPERS, class).contains(&method), "{method}");

        let page = format!("#' @name convert-{from}-to-{to}\n#' @rdname {class}\n");
        assert_eq!(WRAPPERS.matches(&page).count(), 1, "{page}");
        assert!(WRAPPERS.find(&page) < Some(last_class), "{page}");
    }
    assert_eq!(
        class_text(&WRAPPERS, "TypedKelvin").replace("Typed", "Named"),
        class_text(&WRAPPERS, "NamedKelvin")
    );
}

/// R evaluates the class of a property while it defines the class that has it.
#[test]
fn a_class_follows_the_classes_of_its_properties() {
    let property = |class: &str, constraint: &str| {
        let text = class_text(&WRAPPERS, class);
        assert!(text.contains(&format!("class = {constraint},")), "{text}");
    };
    // `Forecast` is in an earlier file than `Celsius`.
    property("Forecast", "Celsius");
    assert!(defined("Celsius") < defined("Forecast"));
    // Two classes with a property of each other, and one of its own type.
    property("Left", "S7::class_any");
    property("Right", "Left");
    assert!(defined("Left") < defined("Right"));
    property("Node", "S7::class_any");
}

/// Nothing else that R evaluates when it loads the package names a class before
/// its definition: a second dispatch argument takes any class, and trait
/// methods follow the classes.
#[test]
fn other_registrations_need_no_order() {
    let warmer =
        "S7::`method<-`(warmer, list(Forecast, S7::class_any), value = function(x, other, ...)";
    assert!(WRAPPERS.contains(warmer), "{}", *WRAPPERS);
    let last_class = WRAPPERS.rfind(" <- S7::new_class(").unwrap();
    let trait_method = WRAPPERS
        .find("S7::`method<-`(s7_trait_Reading_reading, .s7_class_Forecast,")
        .unwrap_or_else(|| panic!("no trait method:\n{}", *WRAPPERS));
    assert!(trait_method > last_class);
}
