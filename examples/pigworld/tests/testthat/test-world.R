# The world of the README and the tutorial, with single parameters replaced.
new_world <- function(...) {
  arguments <- list(
    n_initial = 50,
    food_per_tick = 4,
    move_cost = 1,
    reproduction_threshold = 80,
    max_age = 100,
    interaction_radius = 2,
    seed = 42
  )
  do.call(World$new, utils::modifyList(arguments, list(...)))
}

test_that("a new world holds the requested pigs", {
  world <- new_world()

  expect_s3_class(world, "World")
  expect_identical(world$get_tick(), 0L)
  expect_identical(world$population(), 50L)
  expect_length(world$x_positions(), 50)
  expect_length(world$y_positions(), 50)
  expect_identical(world$energies(), rep(50, 50))
  expect_identical(world$ages(), rep(0L, 50))
  expect_identical(world$age_histogram(), 50L)
  expect_identical(world$summary(), "Tick 0: 50 pigs, mean energy 50.0")
})

test_that("the constructor refuses impossible arguments", {
  expect_error(new_world(n_initial = -1), "n_initial")
  expect_error(new_world(n_initial = 1.5), "n_initial")
  expect_error(new_world(max_age = NA), "max_age")
  expect_error(new_world(food_per_tick = "a lot"), "food_per_tick")
})

test_that("the same seed gives the same world", {
  expect_identical(new_world()$run(20)$snapshot(), new_world()$run(20)$snapshot())
  expect_false(identical(new_world()$x_positions(), new_world(seed = 1)$x_positions()))
})

test_that("the README and the tutorial show what the package does", {
  # A new release of rand may change this. Then update their output too.
  expect_identical(new_world()$run(100)$summary(), "Tick 100: 346 pigs, mean energy 48.4")
})

test_that("step() changes the world in place and returns it invisibly", {
  world <- new_world()
  stepped <- withVisible(world$step())

  expect_false(stepped$visible)
  expect_identical(stepped$value$get_tick(), 1L)
  expect_identical(world$get_tick(), 1L)
  expect_identical(world$ages(), rep(1L, world$population()))
})

test_that("run() is step() several times", {
  stepped <- new_world()
  for (tick in 1:10) stepped$step()
  ran <- withVisible(new_world()$run(10))

  expect_false(ran$visible)
  expect_identical(ran$value$get_tick(), 10L)
  expect_identical(ran$value$snapshot(), stepped$snapshot())
  expect_error(stepped$run(-1), "steps")
})

test_that("a pig eats, walks and loses one energy per neighbor", {
  # Nobody competes at radius 0, and everybody does at an infinite one.
  expect_identical(new_world(n_initial = 3, interaction_radius = 0)$step()$energies(), rep(53, 3))
  expect_identical(new_world(n_initial = 3, interaction_radius = Inf)$step()$energies(), rep(51, 3))
})

test_that("well-fed pigs have piglets with new ids", {
  world <- new_world(n_initial = 2, food_per_tick = 41, interaction_radius = 0)
  world$step()
  pigs <- world$snapshot()

  expect_identical(pigs$id, 0:3)
  expect_equal(pigs$energy, c(45, 45, 27, 27))
  expect_identical(pigs$age, c(1L, 1L, 0L, 0L))
})

test_that("starved and old pigs die", {
  expect_identical(new_world(food_per_tick = 0, move_cost = 50)$step()$population(), 0L)
  expect_identical(new_world(max_age = 5, interaction_radius = 0)$run(4)$population(), 50L)
  expect_identical(new_world(max_age = 5, interaction_radius = 0)$run(5)$population(), 0L)
})

test_that("age_histogram() counts the pigs per ten ticks", {
  world <- new_world()$run(60)
  bins <- world$ages() %/% 10L

  expect_type(world$age_histogram(), "integer")
  expect_identical(world$age_histogram(), tabulate(bins + 1L))
})

test_that("snapshot() has one row per pig", {
  world <- new_world()$run(20)
  pigs <- world$snapshot()

  expect_s3_class(pigs, "data.frame", exact = TRUE)
  expect_identical(
    vapply(pigs, typeof, ""),
    c(id = "integer", x = "double", y = "double", energy = "double", age = "integer")
  )
  expect_identical(nrow(pigs), world$population())
  expect_identical(pigs$x, world$x_positions())
  expect_identical(pigs$y, world$y_positions())
  expect_identical(pigs$energy, world$energies())
  expect_identical(pigs$age, world$ages())
  expect_identical(anyDuplicated(pigs$id), 0L)

  # A copy: the next tick leaves it alone.
  before <- pigs$x + 0
  world$step()
  expect_identical(pigs$x, before)
})

test_that("a world without pigs still answers", {
  world <- new_world(n_initial = 0)$run(3)
  pigs <- world$snapshot()

  expect_identical(world$summary(), "Tick 3: 0 pigs")
  expect_identical(world$age_histogram(), integer())
  expect_identical(names(pigs), c("id", "x", "y", "energy", "age"))
  expect_identical(nrow(pigs), 0L)
  expect_identical(vapply(pigs, typeof, ""), vapply(new_world()$snapshot(), typeof, ""))
})
