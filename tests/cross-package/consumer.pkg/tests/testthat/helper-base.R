# Test expressions run with the package namespace as parent. Keep the
# collision fixtures there, but use base R in the assertions themselves.
environment <- base::environment
inherits <- base::inherits
match <- base::match
