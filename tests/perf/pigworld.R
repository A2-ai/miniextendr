# Run with `just bench-pigworld` after installing the showcase. Keep package
# loading separate from warmed calls, including the first use of Rayon.
clock <- bench::hires_time
start <- clock()
ns <- loadNamespace("pigworld")
load_ns <- as.numeric(clock() - start) * 1e9
World <- ns$World
distance <- ns$distance
new_world <- function() World$new(50, 4, 1, 80, 100, 2, 42)

# The tutorial runs all ticks in Rust. Monitoring gives R a reason to cross
# the boundary repeatedly, rather than just splitting one call into 100.
batch <- function() {
  w <- new_world()
  w$run(100)
  list(w$summary(), w$snapshot())
}
monitor <- function() {
  w <- new_world()
  population <- integer(100)
  energy <- numeric(100)
  for (i in seq_len(100)) {
    w$step()
    population[i] <- w$population()
    energy[i] <- mean(w$energies())
  }
  list(population, energy, w$summary(), w$snapshot())
}
world <- new_world()
world$run(100)
bound <- world$population
observed <- monitor()
stopifnot(
  identical(batch(), observed[3:4]),
  identical(observed[[1]][100], bound()),
  identical(observed[[2]][100], mean(world$energies())),
  identical(world$summary(), "Tick 100: 346 pigs, mean energy 48.4"),
  identical(distance(0, 0, 3, 4), 5)
)

calls <- bench::mark(
  distance = distance(0, 0, 3, 4), population = world$population(),
  prebound = bound(), summary = world$summary(), snapshot = world$snapshot(),
  iterations = 2000, check = FALSE, memory = FALSE, filter_gc = FALSE
)
workloads <- bench::mark(
  batch = batch(), monitor = monitor(),
  iterations = 31, check = FALSE, memory = FALSE, filter_gc = FALSE
)

# Count installed bytes, not source files or the Cargo target directory.
pkg <- find.package("pigworld")
dll <- getLoadedDLLs()[["pigworld"]][["path"]]
darwin <- identical(Sys.info()[["sysname"]], "Darwin")
inspect <- function(tool, args) {
  lines <- system2(tool, c(args, shQuote(dll)), stdout = TRUE, env = "LC_ALL=C")
  stopifnot(is.null(attr(lines, "status")))
  lines
}
sections <- inspect("size", if (darwin) "-m" else "-A")
pattern <- if (darwin) "^Section __text: +" else "^\\.text +"
text <- grep(pattern, trimws(sections), value = TRUE)
stopifnot(length(text) == 1L)
code <- as.numeric(sub(" .*", "", sub(pattern, "", text)))
exports <- inspect("nm", if (darwin) "-gUj" else c("-D", "--defined-only", "-j"))
stopifnot(code > 0, (if (darwin) "_R_init_pigworld" else "R_init_pigworld") %in% exports)
metrics <- c(
  `Installed package (bytes)` = sum(file.size(list.files(pkg, all.files = TRUE, recursive = TRUE,
                                                         full.names = TRUE))),
  `DLL (bytes)` = file.size(dll), `Executable text (bytes)` = code,
  `Native exports` = length(exports), `Namespace load (ns)` = load_ns,
  setNames(as.numeric(calls$median) * 1e9, paste(names(calls$expression), "(ns)")),
  setNames(as.numeric(workloads$median) * 1e6, paste(names(workloads$expression), "100 ticks (us)"))
)
write.csv(data.frame(pigworld = names(metrics), value = round(unname(metrics)),
                     commit = Sys.getenv("GITHUB_SHA", "local"), R = as.character(getRversion())),
          stdout(), row.names = FALSE)
