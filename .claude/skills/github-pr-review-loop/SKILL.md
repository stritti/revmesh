---
name: github-pr-review-loop
description: >-
  Run the pull-request review loop for this repo: after every push (and on a standing cadence for
  open PRs), read new review comments and reviews, fix the findings on the PR's head branch, run the
  local CI gates, push again, resolve each fixed review thread with GraphQL `resolveReviewThread`,
  watch merge conflicts (`mergeable`/`mergeStateStatus`, merge `origin/main` into dirty branches) and
  newly appearing PRs, and keep the pipeline green (`statusCheckRollup` has no FAILURE/pending required
  checks) before handing the PR over. Use for every new PR created in `stritti/revmesh` automatically.
license: MIT
---

# GitHub PR review loop

Use this skill automatically for **every new PR** opened in this repository, and as the standing loop
while PRs are open. A PR is only done when: all review threads are resolved, the branch is mergeable,
and the pipeline is green.

## Standing rules

- Update an existing PR's head branch in place; never delete branches or open a replacement PR for
  the same work. Use `--force-with-lease` only when the remote branch was rewritten by the environment.
- Conventional Commits for commit messages and PR titles.
- After a push, the reviewer bot (`chatgpt-codex-connector`) re-reviews; expect new findings and loop
  until none remain.
- Never merge PRs yourself; just deliver a green, conflict-free, review-clean branch.

## Poll loop (run after each push and about every 5 minutes while PRs are open)

```sh
gh pr list --repo stritti/revmesh --state open --json number,title,headRefName,mergeable,mergeStateStatus,url
```

For each open PR number `$n`, check unresolved review threads and CI:

```sh
# unresolved threads (and latest bodies)
cat > /tmp/q10.graphql <<'EOF'
query($owner:String!,$repo:String!,$number:Int!){repository(owner:$owner,name:$repo){pullRequest(number:$number){number reviewThreads(first:100){nodes{id isResolved comments(first:5){nodes{body author{login}}}}}}}}
EOF
gh api graphql -f query="$(cat /tmp/q10.graphql)" -F owner=stritti -F repo=revmesh -F number=$n

# CI rollup: fail on any CheckRun conclusion not SUCCESS/NEUTRAL/SKIPPED (None = still pending)
cat > /tmp/q11.graphql <<'EOF'
query($owner:String!,$repo:String!,$number:Int!){repository(owner:$owner,name:$repo){pullRequest(number:$number){number statusCheckRollup{contexts(first:100){nodes{__typename ... on CheckRun{name conclusion status} ... on StatusContext{context state}}}}}}}
EOF
gh api graphql -f query="$(cat /tmp/q11.graphql)" -F owner=stritti -F repo=revmesh -F number=$n
```

Merge conflicts: when `mergeable != MERGEABLE`, fetch, merge `origin/main` into the PR branch,
resolve conflicts (docs usually union both sides), run the checks, push.

Release follow-up: when a `chore: release x.y.z` PR has merged, or when the version in
`solidcraft-workshop.json` on `origin/main` is older than the latest release, do section 3 of
`release-cut` in its own PR, without being asked. Check this once per new PR:

```sh
gh api repos/stritti/revmesh/releases/latest --jq .tag_name
git show origin/main:solidcraft-workshop.json | jq -r .version
```

## Fix a review thread

1. Read the thread body (`q10`/a `q2` variant with `path`/`line`).
2. Check out the PR head: `git fetch origin 'refs/pull/*/head:refs/remotes/pr/*'` then
   `git checkout -B prNNN pr/NNN`.
3. Implement the fix on that branch with a focused conventional commit.
4. Run the local gates before pushing:

```sh
cargo fmt --all -- --check
cargo test -p revmesh-core --lib
cargo clippy --workspace --all-targets -- -D warnings
cargo clippy -p revmesh-plugin -p revmesh-convert -p revmesh-core --target wasm32-unknown-unknown -- -D warnings
cargo +1.88 check --workspace --all-targets
python3 scripts/baseline.py --check
python3 scripts/corpus.py results   # commit corpus/results.json when it changes
```

5. Push the same head branch (`git push -u origin HEAD:<headRefName>`; before pushing after divergence,
   `git fetch origin <headRefName>` and compare).
6. Resolve the fixed thread via GraphQL:

```sh
cat > /tmp/resolve.graphql <<'EOF'
mutation($id: ID!){ resolveReviewThread(input:{threadId:$id}){ thread { id isResolved } } }
EOF
gh api graphql -f query="$(cat /tmp/resolve.graphql)" -F id=<PRRT_...>
```

7. Re-poll: the push triggers a fresh review; only stop when no unresolved threads and no failing CI
   checks remain on the PR.

## Pipeline green

Before reporting a PR as ready, `statusCheckRollup` must show no `FAILURE` check runs and no required
check still pending. If logs are not downloadable through the proxy, reproduce the failing job locally
with the commands above and fix the root cause; do not retry blindly (rate-limit 429: wait ~60 s, retry
once, then surface the error).

When changing skills, edit the canonical `.agents/skills/` copy and run
`cargo xtask skills --sync`; all four mirrors must be byte-identical.
