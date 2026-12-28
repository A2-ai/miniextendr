//! Tests for S7-style impl blocks (e.g., `#[miniextendr(s7)] impl Foo`).

use miniextendr_api::miniextendr;

/// A simple counter that demonstrates S7-style impl block support.
/// This gets exported as an S7 class with new_generic methods.
#[derive(miniextendr_api::ExternalPtr)]
pub struct S7Counter {
    value: i32,
}

/// S7 counter class with new_generic method dispatch.
#[miniextendr(s7, internal)]
impl S7Counter {
    /// Creates a new counter with the given initial value.
    /// @param initial Integer initial counter value.
    pub fn new(initial: i32) -> Self {
        S7Counter { value: initial }
    }

    /// Returns the current value (S7-specific method name to avoid conflicts).
    pub fn s7_value(&self) -> i32 {
        self.value
    }

    /// Increments the counter by 1 and returns the new value.
    pub fn s7_inc(&mut self) -> i32 {
        self.value += 1;
        self.value
    }

    /// Adds the given amount to the counter and returns the new value.
    pub fn s7_add(&mut self, amount: i32) -> i32 {
        self.value += amount;
        self.value
    }

    /// A static method that returns a default counter (value = 0).
    pub fn default_counter() -> Self {
        S7Counter { value: 0 }
    }
}

/// Demonstrates S7 computed and dynamic properties.
///
/// This shows how to use `#[s7(getter)]` for computed properties (read-only)
/// and `#[s7(getter)]` + `#[s7(setter)]` for dynamic properties (read-write).
#[derive(miniextendr_api::ExternalPtr)]
pub struct S7Range {
    start: f64,
    end: f64,
}

/// S7 range class demonstrating computed and dynamic properties.
#[miniextendr(s7, internal)]
impl S7Range {
    /// Creates a new range with the given start and end values.
    /// @param start Numeric start of the range.
    /// @param end Numeric end of the range.
    pub fn new(start: f64, end: f64) -> Self {
        S7Range { start, end }
    }

    /// Computed property: read-only length of the range.
    ///
    /// This becomes an S7 property accessed as `obj@length` in R.
    /// Since there's no setter, it is a computed (read-only) property.
    ///
    /// The value is always `end - start` and is recomputed on each access.
    #[miniextendr(s7(getter))]
    pub fn length(&self) -> f64 {
        self.end - self.start
    }

    /// Dynamic property getter: read the midpoint.
    ///
    /// Combined with set_midpoint, this creates a dynamic property
    /// that can be both read and written.
    #[miniextendr(s7(getter, prop = "midpoint"))]
    pub fn get_midpoint(&self) -> f64 {
        self.start.midpoint(self.end)
    }

    /// Dynamic property setter: set the midpoint (adjusts start and end).
    ///
    /// When the midpoint is set, both start and end are adjusted
    /// to maintain the current length while centering on the new midpoint.
    #[miniextendr(s7(setter, prop = "midpoint"))]
    pub fn set_midpoint(&mut self, value: f64) {
        let half_length = self.end.midpoint(-self.start);
        self.start = value - half_length;
        self.end = value + half_length;
    }

    /// Regular method: returns the start value.
    pub fn s7_start(&self) -> f64 {
        self.start
    }

    /// Regular method: returns the end value.
    pub fn s7_end(&self) -> f64 {
        self.end
    }
}

/// Demonstrates S7 Phase 2 property patterns: default, required, deprecated.
///
/// This struct shows the new property validation and pattern features.
#[derive(miniextendr_api::ExternalPtr)]
pub struct S7Config {
    name: String,
    score: f64,
    version: i32,
}

/// S7 config class demonstrating default, required, and deprecated properties.
#[miniextendr(s7, internal)]
impl S7Config {
    /// Creates a new config.
    /// @param name Character name (required property).
    /// @param score Numeric score (property with default).
    /// @param version Integer version number.
    pub fn new(name: String, score: f64, version: i32) -> Self {
        S7Config {
            name,
            score,
            version,
        }
    }

    /// Property with default value.
    #[miniextendr(s7(getter, default = "0.0"))]
    pub fn score(&self) -> f64 {
        self.score
    }

    /// Setter for score property.
    #[miniextendr(s7(setter, prop = "score"))]
    pub fn set_score(&mut self, value: f64) {
        self.score = value;
    }

    /// Required property - must be provided.
    #[miniextendr(s7(getter, required))]
    pub fn name(&self) -> String {
        self.name.clone()
    }

    /// Deprecated property - emits warning when accessed.
    #[miniextendr(s7(getter, deprecated = "Use 'version' property instead"))]
    pub fn old_version(&self) -> i32 {
        self.version
    }

    /// Regular getter for version.
    pub fn get_version(&self) -> i32 {
        self.version
    }
}

/// Demonstrates S7 Phase 3 generic dispatch control.
#[derive(miniextendr_api::ExternalPtr)]
pub struct S7Strict {
    value: i32,
}

/// S7 class demonstrating strict generic dispatch (no_dots) and fallback.
#[miniextendr(s7, internal)]
impl S7Strict {
    /// @param value Integer value to store.
    pub fn new(value: i32) -> Self {
        S7Strict { value }
    }

    /// Length method without `...` (strict generic).
    #[miniextendr(s7(no_dots))]
    pub fn strict_length(&self) -> i32 {
        self.value
    }

    /// Method with fallback to class_any.
    #[miniextendr(s7(fallback))]
    pub fn describe_any(&self) -> String {
        format!("S7Strict with value {}", self.value)
    }
}

// region: S7 Phase 4: convert() methods - type coercion between S7 classes

/// Temperature in Celsius - demonstrates convert_to pattern.
/// Note: This class is defined first, so it cannot use convert_from
/// to reference S7Fahrenheit (which is defined later).
#[derive(miniextendr_api::ExternalPtr)]
pub struct S7Celsius {
    value: f64,
}

/// S7 Celsius temperature class (convert_to target for Fahrenheit).
#[miniextendr(s7, internal)]
impl S7Celsius {
    /// @param value Numeric temperature in Celsius.
    pub fn new(value: f64) -> Self {
        S7Celsius { value }
    }

    /// Get the temperature value.
    pub fn value(&self) -> f64 {
        self.value
    }
}

/// Temperature in Fahrenheit - demonstrates convert_from and convert_to patterns.
#[derive(miniextendr_api::ExternalPtr)]
pub struct S7Fahrenheit {
    value: f64,
}

/// S7 Fahrenheit temperature class with convert_from and convert_to methods.
#[miniextendr(s7, internal)]
impl S7Fahrenheit {
    /// @param value Numeric temperature in Fahrenheit.
    pub fn new(value: f64) -> Self {
        S7Fahrenheit { value }
    }

    /// Get the temperature value.
    pub fn value(&self) -> f64 {
        self.value
    }

    /// Convert Fahrenheit from Celsius.
    /// Uses S7::convert() for type coercion: S7::convert(celsius_obj, S7Fahrenheit)
    #[miniextendr(s7(convert_from = "S7Celsius"))]
    pub fn from_celsius(c: &S7Celsius) -> Self {
        S7Fahrenheit {
            value: c.value * 9.0 / 5.0 + 32.0,
        }
    }

    /// Convert Fahrenheit to Celsius.
    /// Uses S7::convert() for type coercion: S7::convert(fahrenheit_obj, S7Celsius)
    #[miniextendr(s7(convert_to = "S7Celsius"))]
    pub fn to_celsius(&self) -> S7Celsius {
        S7Celsius {
            value: (self.value - 32.0) * 5.0 / 9.0,
        }
    }
}

/// An abstract S7 base class.
#[derive(miniextendr_api::ExternalPtr)]
pub struct S7Shape {
    name: String,
}

/// S7 abstract base shape class for inheritance testing.
#[miniextendr(s7(abstract), internal)]
impl S7Shape {
    /// Creates a new shape.
    /// @param name Character name of the shape.
    pub fn new(name: String) -> Self {
        S7Shape { name }
    }

    /// Returns the shape name.
    pub fn shape_name(&self) -> String {
        self.name.clone()
    }
}

/// A concrete S7 class inheriting from S7Shape.
#[derive(miniextendr_api::ExternalPtr)]
pub struct S7Circle {
    radius: f64,
}

/// S7 concrete circle class inheriting from S7Shape.
#[miniextendr(s7(parent = "S7Shape"), internal)]
impl S7Circle {
    /// Creates a new circle.
    /// @param radius Numeric radius of the circle.
    pub fn new(radius: f64) -> Self {
        S7Circle { radius }
    }

    /// Returns the area.
    pub fn circle_area(&self) -> f64 {
        std::f64::consts::PI * self.radius * self.radius
    }
}
// endregion

// region: S7 Multi-Level Inheritance: S7Animal (abstract) → S7Dog → S7GoldenRetriever

/// Abstract base: all animals have a kind and a number of legs.
#[derive(miniextendr_api::ExternalPtr)]
pub struct S7Animal {
    kind: String,
    legs: i32,
}

/// S7 abstract animal base class for multi-level inheritance testing.
#[miniextendr(s7(abstract), internal)]
impl S7Animal {
    /// @param kind Character kind of animal.
    /// @param legs Integer number of legs.
    pub fn new(kind: String, legs: i32) -> Self {
        S7Animal { kind, legs }
    }

    /// Returns the animal kind - should be callable on all descendants.
    pub fn animal_kind(&self) -> String {
        self.kind.clone()
    }

    /// Computed property: number of legs.
    #[miniextendr(s7(getter))]
    pub fn legs(&self) -> i32 {
        self.legs
    }
}

/// Mid-level: dogs are animals with a breed.
#[derive(miniextendr_api::ExternalPtr)]
pub struct S7Dog {
    breed: String,
}

/// S7 dog class inheriting from S7Animal (mid-level in chain).
#[miniextendr(s7(parent = "S7Animal"), internal)]
impl S7Dog {
    /// @param breed Character breed of the dog.
    pub fn new(breed: String) -> Self {
        S7Dog { breed }
    }

    /// Returns the dog breed.
    pub fn dog_breed(&self) -> String {
        self.breed.clone()
    }

    /// All dogs bark.
    pub fn bark(&self) -> String {
        "woof".to_string()
    }
}

/// Leaf-level: golden retrievers are dogs with a name.
#[derive(miniextendr_api::ExternalPtr)]
pub struct S7GoldenRetriever {
    name: String,
}

/// S7 golden retriever class (leaf-level in 3-level inheritance chain).
#[miniextendr(s7(parent = "S7Dog"), internal)]
impl S7GoldenRetriever {
    /// @param name Character name of the dog.
    pub fn new(name: String) -> Self {
        S7GoldenRetriever { name }
    }

    /// Returns the dog's name.
    pub fn retriever_name(&self) -> String {
        self.name.clone()
    }

    /// Returns the coat color.
    pub fn color(&self) -> String {
        "golden".to_string()
    }
}
// endregion

// region: S7 class = "Override" — class name override resolution test

/// Geometric shape with a `class = "Shape"` override.
///
/// The Rust type is `S7OverrideShape` but the R-visible class name is `Shape`.
/// A child class that references `s7(parent = "S7OverrideShape")` must emit
/// `parent = Shape` (not `parent = S7OverrideShape`) after placeholder resolution.
#[derive(miniextendr_api::ExternalPtr)]
pub struct S7OverrideShape {
    kind: String,
}

/// S7 shape class with overridden R class name `Shape`.
#[miniextendr(s7, class = "Shape", internal)]
impl S7OverrideShape {
    /// @param kind Character kind of the shape.
    pub fn new(kind: String) -> Self {
        S7OverrideShape { kind }
    }

    /// Returns the kind of shape.
    pub fn shape_kind(&self) -> String {
        self.kind.clone()
    }
}

/// A child class whose parent is `S7OverrideShape` (R class name `Shape`).
///
/// The generated wrapper must say `parent = Shape`, not `parent = S7OverrideShape`,
/// because the placeholder `.__MX_CLASS_REF_S7OverrideShape__` is resolved to
/// `Shape` via the `MX_CLASS_BLOCKS` entry emitted by the parent's `#[miniextendr]`.
#[derive(miniextendr_api::ExternalPtr)]
pub struct S7OverrideCircle {
    radius: f64,
}

/// S7 circle child class with overridden parent name resolution.
#[miniextendr(s7(parent = "S7OverrideShape"), internal)]
impl S7OverrideCircle {
    /// @param radius Numeric radius of the circle.
    pub fn new(radius: f64) -> Self {
        S7OverrideCircle { radius }
    }

    /// Returns the radius.
    pub fn override_radius(&self) -> f64 {
        self.radius
    }
}
// endregion

// region: S7 class whose abstract parent is written in R (#2387)
//
// `MxS7HandShape` is an abstract S7 class (`abstract = TRUE`) that the package
// defines in `R/hand_s7_shape.R`, so no Rust type registers it: the wrapper
// names it as written. The parent constructor supplies its own property
// defaults inside S7::new_object, including when wrapping a returned pointer.

/// A square whose S7 parent is an abstract class written in R.
#[derive(miniextendr_api::ExternalPtr)]
pub struct MxS7HandSquare {
    side: f64,
}

/// S7 square class whose abstract parent, `MxS7HandShape`, is written in R.
#[miniextendr(s7(parent = "MxS7HandShape"), internal)]
impl MxS7HandSquare {
    /// @param side Numeric side length of the square.
    pub fn new(side: f64) -> Self {
        MxS7HandSquare { side }
    }

    /// Returns the area.
    pub fn hand_square_area(&self) -> f64 {
        self.side * self.side
    }

    /// Returns a square with each side multiplied by `by`.
    /// @param by Numeric factor.
    pub fn hand_square_scaled(&self, by: f64) -> Self {
        MxS7HandSquare {
            side: self.side * by,
        }
    }
}
// endregion

// region: S7 parent with required arguments (#2387)

#[derive(Clone, miniextendr_api::ExternalPtr)]
pub struct MxS7Tagged;

/// @noRd
#[miniextendr(
    s7(parent = "MxS7HandTag", parent_args = "label = 'child', source = .ptr"),
    noexport
)]
impl MxS7Tagged {
    pub fn new() -> Self {
        Self
    }

    pub fn copy_tagged(&self) -> Self {
        self.clone()
    }
}
// endregion

// region: Cross-type S7 property class resolution (#154)
//
// `S7PropInner` is a plain S7 class. `S7PropOuter` has a getter returning
// `S7PropInner`, exercising the `.__MX_S7_PROP_CLASS_<Type>__` placeholder
// and its write-time resolution against `MX_CLASS_BLOCKS`. Before #154 the
// getter's return type would have fallen through to `S7::class_any`; now
// the property constraint pins to `S7PropInner`.

#[derive(miniextendr_api::ExternalPtr)]
pub struct S7PropInner {
    label: String,
}

/// Inner S7 class referenced by a property on [`S7PropOuter`].
#[miniextendr(s7, internal)]
impl S7PropInner {
    /// @param label Character label of the inner class.
    pub fn new(label: String) -> Self {
        S7PropInner {
            label: label.to_string(),
        }
    }

    /// Returns the inner class label.
    pub fn label(&self) -> String {
        self.label.clone()
    }
}

#[derive(miniextendr_api::ExternalPtr)]
pub struct S7PropOuter {
    inner: String,
}

/// Outer S7 class with a getter returning another S7 class.
#[miniextendr(s7, internal)]
impl S7PropOuter {
    /// @param inner_label Label used to reconstruct the inner class.
    pub fn new(inner_label: String) -> Self {
        S7PropOuter { inner: inner_label }
    }

    /// Getter whose return type is another S7 class. The generated
    /// `S7::new_property(class = ...)` should resolve to `S7PropInner`
    /// (not `S7::class_any`) via the `.__MX_S7_PROP_CLASS_S7PropInner__`
    /// write-time placeholder (see `#154`).
    #[miniextendr(s7(getter, prop = "inner"))]
    pub fn inner_value(&self) -> S7PropInner {
        S7PropInner {
            label: self.inner.clone(),
        }
    }
}
// endregion

// region: S7NonGenericCollision — #1114 regression fixture

/// S7 class whose method names deliberately collide with plain (non-generic)
/// base/stats closures (`var`, `get`). Before #1114 an `#[miniextendr(s7)]`
/// impl with these names failed `R CMD INSTALL`: the generated guard skipped
/// `S7::new_generic` because the name already existed, then
/// `S7::method(<plain closure>, ...) <-` errored at load. The usability
/// classifier now shadows the base closure with a package-local S7 generic and
/// registers a `class_any` fallback delegating to the masked function.
///
/// The generics are exported (not `internal`) so the collision + masking path
/// is exercised on default-feature builds, not just the `s7-default` leg.
#[derive(miniextendr_api::ExternalPtr)]
pub struct S7NonGenericCollision {
    values: Vec<f64>,
}

/// S7 class exercising the #1114 base-name-collision fix.
#[miniextendr(s7)]
impl S7NonGenericCollision {
    /// Create a gauge from a numeric vector.
    /// @param values Numeric vector held by the gauge.
    /// @return A gauge that stores the supplied values.
    /// @examples
    /// S7NonGenericCollision(c(2, 3))
    pub fn new(values: Vec<f64>) -> Self {
        S7NonGenericCollision { values }
    }

    /// Collides with `stats::var`. Returns the *sum* (not the variance) so a
    /// test can tell our dispatched method apart from the masked `stats::var`
    /// fallback.
    pub fn var(&self) -> f64 {
        self.values.iter().sum()
    }

    /// Collides with `base::get`. Returns the first element.
    pub fn get(&self) -> f64 {
        self.values[0]
    }
}
// endregion
