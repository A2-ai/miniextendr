test_that("a nested package links the core and bridge and shares the package build tree", {
  skip_if_not(nzchar(Sys.which("cargo")))
  skip_if_not_installed("jsonlite")
  local_mocked_bindings(miniextendr_autoconf = function(...) invisible(),
                        .package = "minirextendr")
  root <- file.path(withr::local_tempdir(), "some-dice")
  suppressMessages(create_miniextendr_monorepo(root, rpkg_name = "r/bindings", open = FALSE))
  expect_false(file.exists(file.path(root, ".vscode", "settings.json")))
  expect_true("!.vscode/settings.json" %in% readLines(file.path(root, ".gitignore")))
  expect_error(use_vscode(root), "rpkg_subdir")
  file <- suppressMessages(use_vscode(root, rpkg_subdir = "r/bindings"))
  settings <- jsonlite::read_json(file)
  expect_identical(settings[["rust-analyzer.linkedProjects"]], list(
    "${workspaceFolder}/some-dice/Cargo.toml",
    "${workspaceFolder}/r/bindings/src/rust/Cargo.toml"
  ))
  expect_true(settings[["rust-analyzer.check.allTargets"]])
  expect_identical(settings[["rust-analyzer.cargo.targetDir"]],
                   "${workspaceFolder}/r/bindings/rust-target")
  for (key in c("terminal.integrated.env.linux", "terminal.integrated.env.osx")) {
    expect_identical(settings[[key]]$RV_LINK_MODE, "symlink")
    expect_identical(settings[[key]]$NOT_CRAN, "true")
    expect_null(settings[[key]]$CARGO_PROFILE)
  }
  expect_false(settings$explorer.excludeGitIgnore)
  expect_false(settings$files.exclude[["**/*-wrappers.R"]])
  expect_false(settings$search.exclude[["**/*-wrappers.R"]])
  expect_false(settings$search.useIgnoreFiles)
  expect_false(settings$search.useGlobalIgnoreFiles)
  expect_false(settings$search.useParentIgnoreFiles)
  for (key in c("**/target", "**/rust-target", "**/ra-target", "**/ra_target", "rv/library", "dist")) {
    expect_true(settings$search.exclude[[key]])
  }

  # Unignoring settings.json alone is ineffective when Git ignores its parent.
  ignored <- system2("git", c("-C", shQuote(root), "check-ignore", "--no-index",
                             ".vscode/settings.json", ".vscode/launch.json",
                             "r/bindings/.vscode/settings.json",
                             "r/bindings/R/some.dice-wrappers.R"), stdout = TRUE)
  expect_identical(ignored, c(".vscode/launch.json", "r/bindings/.vscode/settings.json",
                              "r/bindings/R/some.dice-wrappers.R"))
})

test_that("an existing root crate keeps unrelated editor settings and a legacy ignore file", {
  skip_if_not(nzchar(Sys.which("cargo")))
  skip_if_not_installed("jsonlite")
  local_mocked_bindings(miniextendr_autoconf = function(...) invisible(),
                        .package = "minirextendr")
  root <- withr::local_tempdir()
  dir.create(file.path(root, "src"))
  writeLines(c("[package]", 'name = "some-dice"', 'version = "0.1.0"', 'edition = "2024"'),
             file.path(root, "Cargo.toml"))
  file.create(file.path(root, "src", "lib.rs"))
  suppressMessages(use_miniextendr(root, "monorepo", package = "somedice", agent_skills = FALSE))
  writeLines(c("my-output/", ".vscode/"), file.path(root, ".gitignore"))
  dir.create(file.path(root, ".vscode"))
  file <- file.path(root, ".vscode", "settings.json")
  writeLines(c(
    "{",
    '  // Keep the Positron interpreter selection',
    '  "positron.r.defaultInterpreter": ["/usr/local/bin/R"],',
    '  "files.exclude": {"**/*.old": true, "**/*-wrappers.R": true},',
    '  "search.exclude": {"**/scratch": true},',
    '  "terminal.integrated.env.osx": {"CARGO_PROFILE": "custom"},',
    '  "rust-analyzer.linkedProjects": [/* other */ "other/Cargo.toml",],',
    '  "rust-analyzer.cargo.targetDir": "${workspaceFolder}/target",',
    "}"
  ), file)
  suppressMessages(use_vscode(root))
  after <- readLines(file)
  expect_true(any(grepl("// Keep the Positron", after, fixed = TRUE)))
  expect_true(any(grepl("/* other */", after, fixed = TRUE)))
  settings <- jsonlite::read_json(file)
  expect_identical(settings$positron.r.defaultInterpreter, list("/usr/local/bin/R"))
  expect_true(settings$files.exclude[["**/*.old"]])
  expect_false(settings$files.exclude[["**/*-wrappers.R"]])
  expect_true(settings$search.exclude[["**/scratch"]])
  expect_identical(settings$terminal.integrated.env.osx$CARGO_PROFILE, "custom")
  expect_setequal(unlist(settings[["rust-analyzer.linkedProjects"]]), c(
    "other/Cargo.toml", "${workspaceFolder}/Cargo.toml", "${workspaceFolder}/rpkg/src/rust/Cargo.toml"
  ))
  expect_identical(settings[["rust-analyzer.cargo.targetDir"]], "${workspaceFolder}/rpkg/rust-target")
  ignores <- readLines(file.path(root, ".gitignore"))
  expect_true("my-output/" %in% ignores)
  expect_identical(system2("git", c("init", "--quiet", shQuote(root))), 0L)
  expect_identical(system2("git", c("-C", shQuote(root), "check-ignore", "--no-index",
                                  ".vscode/settings.json", ".vscode/launch.json"), stdout = TRUE),
                   ".vscode/launch.json")
  suppressMessages(use_vscode(root))
  expect_identical(readLines(file), after)
  expect_identical(readLines(file.path(root, ".gitignore")), ignores)
  for (invalid in c("{ broken", "[]", '{"files.exclude":[]}', '{"rust-analyzer.linkedProjects":{}}')) {
    writeLines(invalid, file)
    expect_error(use_vscode(root), "settings.json")
    expect_identical(readLines(file), invalid)
  }
})

test_that("a binding can select a non-root member whose path differs from its name", {
  skip_if_not(nzchar(Sys.which("cargo")))
  skip_if_not_installed("jsonlite")
  local_mocked_bindings(miniextendr_autoconf = function(...) invisible(),
                        .package = "minirextendr")
  root <- withr::local_tempdir()
  for (dir in c(".", "crates/logic")) {
    path <- file.path(root, dir)
    dir.create(file.path(path, "src"), recursive = TRUE)
    name <- if (dir == ".") "root-library" else "my-library"
    writeLines(c("[package]", paste0('name = "', name, '"'), 'version = "0.1.0"',
                 'edition = "2024"', if (dir == ".") c("[workspace]", 'members = ["crates/logic"]')),
               file.path(path, "Cargo.toml"))
    file.create(file.path(path, "src", "lib.rs"))
  }
  suppressMessages(use_miniextendr(root, "monorepo", crate_name = "my-library",
                                   rpkg_name = "bindings", agent_skills = FALSE))
  file <- suppressMessages(use_vscode(root))
  expect_identical(jsonlite::read_json(file)[["rust-analyzer.linkedProjects"]], list(
    "${workspaceFolder}/crates/logic/Cargo.toml",
    "${workspaceFolder}/bindings/src/rust/Cargo.toml"
  ))
})

test_that("editor merges keep relative links, inline projects and nested user data", {
  skip_if_not_installed("jsonlite")
  current <- '{
    "rust-analyzer.linkedProjects": [
      "Cargo.toml",
      {"crates": [{"root_module": "lib.rs", "deps": []}]}
    ],
    "custom": {"strings": ["https://example.org/", "} // ["], "value": null},
    "files.exclude": {"other": {"when": "$(basename).js"}}
  }'
  added <- list("rust-analyzer.linkedProjects" = list(
    "${workspaceFolder}/Cargo.toml", "${workspaceFolder}/rpkg/src/rust/Cargo.toml"
  ), "files.exclude" = list("**/*-wrappers.R" = FALSE))
  merged <- minirextendr:::merge_vscode_settings(current, added)
  before <- jsonlite::parse_json(current)
  after <- jsonlite::parse_json(merged)
  expect_identical(after$custom, before$custom)
  expect_identical(after$files.exclude$other, before$files.exclude$other)
  expect_identical(after[["rust-analyzer.linkedProjects"]], c(
    before[["rust-analyzer.linkedProjects"]], list("${workspaceFolder}/rpkg/src/rust/Cargo.toml")
  ))
  expect_identical(minirextendr:::merge_vscode_settings(merged, added), merged)
})
