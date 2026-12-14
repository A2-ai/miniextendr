#!/usr/bin/env bash
# Convert docs/*.md files into Zola site content.
# Each doc gets frontmatter derived from its # Title line.
# Preserves _index.md (the landing page) untouched.
set -euo pipefail

DOCS_DIR="${1:-docs}"
CONTENT_DIR="${2:-site/content/manual}"

escape_toml_string() {
  printf '%s' "$1" | sed 's/\\/\\\\/g; s/"/\\"/g'
}

extract_description() {
  local doc="$1"
  local raw

  raw=$(
    awk '
      NR == 1 { next }
      /^[[:space:]]*$/ {
        if (capture) exit
        next
      }
      /^#/ {
        if (capture) exit
        next
      }
      /^```/ {
        if (capture) exit
        next
      }
      /^[-*] / {
        if (capture) exit
        next
      }
      /^[0-9]+\. / {
        if (capture) exit
        next
      }
      {
        capture = 1
        print
      }
    ' "$doc"
  )

  if [ -z "$raw" ]; then
    return 0
  fi

  printf '%s' "$raw" \
    | tr '\n' ' ' \
    | sed -E \
      -e 's/[[:space:]]+/ /g' \
      -e 's/^ //; s/ $//' \
      -e 's/\[([^]]+)\]\([^)]+\)/\1/g' \
      -e 's/`//g' \
      -e 's/\*\*([^*]+)\*\*/\1/g' \
      -e 's/\*([^*]+)\*/\1/g' \
      -e 's/_([^_]+)_/\1/g'
}

# Weight mapping for sidebar ordering — important pages first.
# Anything not listed gets weight 50 (alphabetical within that tier).
declare -A WEIGHTS=(
  [GETTING_STARTED]=1
  [ARCHITECTURE]=2
  [TYPE_CONVERSIONS]=3
  [PACKAGES]=4
  [DESCRIPTION_FIELDS]=5
  [CLASS_SYSTEMS]=4
  [ALTREP]=5
  [EXTERNALPTR]=6
  [ERROR_HANDLING]=7
  [THREADS]=8
  [VENDOR]=9
  [FEATURES]=10
  [MINIEXTENDR_ATTRIBUTE]=11
  [ENTRYPOINT]=12
  [ADAPTER_TRAITS]=13
  [ADAPTER_COOKBOOK]=14
  [ARROW]=15
  [RAYON]=16
  [SAFETY]=17
  [GC_PROTECT]=18
  [FFI_GUARD]=19
  [COERCE]=20
  [R_COERCE]=21
  [CONVERSION_MATRIX]=22
  [DATAFRAME]=23
  [CONNECTIONS]=24
  [EXPRESSION_EVAL]=25
  [ENUMS_AND_FACTORS]=26
  [DOTS_TYPED_LIST]=27
  [S3_METHODS]=28
  [ALTREP_EXAMPLES]=29
  [ALTREP_QUICKREF]=30
  [ALTREP_GET_REGION]=30
  [ALTREP_GUARDS]=31
  [ALTREP_SEXP]=32
  [SPARSE_ITERATOR_ALTREP]=33
  [RARRAY]=34
  [RAW_CONVERSIONS]=35
  [SERDE_R]=36
  [VCTRS]=37
  [RNG]=38
  [ENCODING]=39
  [LIFECYCLE]=40
  [STRICT_MODE]=41
  [FEATURE_DEFAULTS]=42
  [NONAPI]=43
  [EXTENDING_MINIEXTENDR]=44
  [TRAIT_ABI]=45
  [TRAIT_AS_R]=46
  [LINKING]=47
  [R_BUILD_SYSTEM]=48
  [TEMPLATES]=49
  [ENGINE]=50
  [ALLOCATOR]=51
  [CACHED_SEXPS]=52
  [PREFER_DERIVES]=53
  [TRACK_CALLER]=54
  [MACRO_ERRORS]=55
  [PROGRESS]=56
  [ENVIRONMENT_VARIABLES]=57
  [DEVELOPER_WORKFLOW]=58
  [MAINTAINER]=59
  [BENCHMARKS]=60
  [TROUBLESHOOTING]=61
  [SMOKE_TEST]=62
  [MINIREXTENDR]=63
  [ORPHAN_RULE_CHALLENGES]=64
  [GAPS]=65
)

# Check before touching the previous manual. Both CI and Pages run this script.
if grep -Fl -- '<!-- maintainer-only -->' "$DOCS_DIR"/*.md >&2; then
  echo "Move maintainer-only documents to docs-internal/ before generating the public manual." >&2
  exit 1
fi

# Remove old generated content (but keep _index.md)
find "$CONTENT_DIR" -maxdepth 1 -name '*.md' ! -name '_index.md' -delete

for doc in "$DOCS_DIR"/*.md; do
  basename=$(basename "$doc" .md)

  # docs/README.md is the documentation index, served by manual/_index.md.
  [ "$basename" = "README" ] && continue

  # Extract title from first # heading
  title=$(head -1 "$doc" | sed 's/^# *//')
  description=$(extract_description "$doc")

  # Convert UPPER_CASE filename to kebab-case slug
  slug=$(echo "$basename" | tr '[:upper:]' '[:lower:]' | tr '_' '-')

  weight=${WEIGHTS[$basename]:-50}

  # Write frontmatter + content (skip the # Title line since Zola renders the title)
  {
    echo "+++"
    echo "title = \"$(escape_toml_string "$title")\""
    echo "weight = ${weight}"
    if [ -n "$description" ]; then
      echo "description = \"$(escape_toml_string "$description")\""
    fi
    echo "+++"
    echo ""
    # Skip the first line (# Title) and any blank line immediately after.
    # Use Zola content links so its checker resolves both pages and fragments.
    tail -n +2 "$doc" | sed '1{
/^$/d
}' | DOCS_DIR="$DOCS_DIR" perl -MCwd=abs_path -MFile::Spec -pe '
  if (/^ {0,3}(\x60{3,}|~{3,})/) {
    if (!$fence) { $fence = $1 }
    elsif (index($1, $fence) == 0 && /^\s*[\x60~]+\s*$/) { $fence = "" }
    next;
  }
  next if $fence;
  s{
    (\x60+)[^\n]*?\1(*SKIP)(*F) |
    ((?:\]\(|^[ ]{0,3}\[[^]]+\]:\s*)<?)
    ((?![a-zA-Z][a-zA-Z0-9+.-]*:|/|@/)[^<>\s)#]+)
    (\#[^>\s)]*)?(?=>?(?:[)\s]|$))
  }{
    my ($prefix, $path, $fragment) = ($2, $3, $4 // "");
    $path =~ s{^\./}{};
    if ($path =~ m{/} || $path !~ /\.md$/) {
      my $file = "$ENV{DOCS_DIR}/$path";
      die "Missing repository link target: $file\n" unless -e $file;
      $path = File::Spec->abs2rel(abs_path($file), abs_path("$ENV{DOCS_DIR}/.."));
      die "Link target outside repository: $file\n" if $path =~ m{^\.\.(?:/|$)};
      my $view = -d $file ? "tree" : "blob";
      "${prefix}https://github.com/A2-ai/miniextendr/$view/main/$path$fragment";
    } else {
      my $page = $path eq "README.md" ? "_index.md" : lc($path) =~ s/_/-/gr;
      "$prefix\@/manual/$page$fragment";
    }
  }gex;
'
  } > "$CONTENT_DIR/${slug}.md"
done

echo "Generated $(find "$CONTENT_DIR" -maxdepth 1 -name '*.md' ! -name '_index.md' | wc -l | tr -d ' ') pages from docs/"
