#!/bin/sh
set -eu

if [ "$#" -lt 1 ]; then
    echo "usage: review-plan.sh <plan-file> [sql-file]" >&2
    exit 2
fi

found=0

for file in "$@"; do
    if [ ! -f "$file" ] || [ ! -r "$file" ]; then
        echo "error: cannot read file '$file'" >&2
        exit 2
    fi

    if awk -v fname="$file" '
    BEGIN {
        hits = 0
        is_sql = (fname ~ /\.sql$/)
        has_plan = 0
        has_analyze = 0
        node_type = ""
        node_line = 1
        plan_rows = 0
        actual_rows = -1
        actual_loops = 1
        removed = 0
        saw_nested = 0
    }
    function flush_node() {
        if (node_type == "") return
        if (node_type == "Seq Scan" && removed > 0) {
            kept = (actual_rows >= 0) ? actual_rows : plan_rows
            total = kept + removed
            if (total > 0 && (removed / total) > 0.90) {
                printf "%s:%d: SK040-R01 Seq Scan filter discarded %.0f of %.0f rows\n", fname, node_line, removed, total
                hits++
            }
        }
        if (actual_rows >= 0 && plan_rows > 0) {
            ratio = (actual_rows == 0 ? 0.001 : actual_rows) / plan_rows
            if (ratio > 10.0 || (actual_rows > 0 && ratio < 0.1) || (actual_rows == 0 && plan_rows > 10)) {
                printf "%s:%d: SK040-R02 Row estimate mismatch (plan=%.0f actual=%.0f)\n", fname, node_line, plan_rows, actual_rows
                hits++
            }
        }
        if (node_type == "Seq Scan" && saw_nested == 1 && actual_loops >= 10) {
            printf "%s:%d: SK040-R04 Nested Loop iterates %.0f times over inner Seq Scan\n", fname, node_line, actual_loops
            hits++
        }
        if (node_type ~ /^Index Scan/ && removed >= 100) {
            kept = (actual_rows >= 0) ? actual_rows : plan_rows
            if ((removed + kept) > 0 && (removed / (removed + kept)) >= 0.50) {
                printf "%s:%d: SK040-R05 Index Scan removed %.0f rows by filter\n", fname, node_line, removed
                hits++
            }
        }
        node_type = ""
        plan_rows = 0
        actual_rows = -1
        actual_loops = 1
        removed = 0
    }
    {
        line = $0
        u = toupper(line)
        if (u ~ /SELECT[[:space:]]+\*/ || u ~ /LIKE[[:space:]]+"\x27%/ || u ~ /LIKE[[:space:]]+\x27%/ || u ~ /WHERE.*(LOWER|UPPER|DATE|CAST)\(/) {
            printf "%s:%d: SK040-R06 SQL query anti-pattern detected\n", fname, NR
            hits++
        }
        if (line ~ /"Node Type"/) {
            flush_node()
            has_plan = 1
            node_line = NR
            if (line ~ /"Seq Scan"/) node_type = "Seq Scan"
            else if (line ~ /"Index Scan"/) node_type = "Index Scan"
            else if (line ~ /"Sort"/) node_type = "Sort"
            else if (line ~ /"Nested Loop"/) { node_type = "Nested Loop"; saw_nested = 1 }
            else node_type = "Other"
        }
        if (line ~ /\(cost=/) {
            flush_node()
            has_plan = 1
            node_line = NR
            if (line ~ /Seq Scan/) node_type = "Seq Scan"
            else if (line ~ /Index Scan/) node_type = "Index Scan"
            else if (line ~ /Sort/) node_type = "Sort"
            else if (line ~ /Nested Loop/) { node_type = "Nested Loop"; saw_nested = 1 }
            else node_type = "Other"
            if (line ~ /actual time=/) has_analyze = 1
        }
        if (line ~ /"Plan Rows"/) {
            sub(/.*"Plan Rows"[[:space:]]*:[[:space:]]*/, "", line)
            sub(/[^0-9.].*/, "", line)
            plan_rows = line + 0
        }
        if (line ~ /"Actual Rows"/) {
            has_analyze = 1
            sub(/.*"Actual Rows"[[:space:]]*:[[:space:]]*/, "", line)
            sub(/[^0-9.].*/, "", line)
            actual_rows = line + 0
        }
        if (line ~ /"Actual Loops"/) {
            sub(/.*"Actual Loops"[[:space:]]*:[[:space:]]*/, "", line)
            sub(/[^0-9.].*/, "", line)
            actual_loops = line + 0
        }
        if (line ~ /Rows Removed by Filter/) {
            sub(/.*Rows Removed by Filter"?[[:space:]]*:[[:space:]]*/, "", line)
            sub(/[^0-9.].*/, "", line)
            removed = line + 0
        }
        if (line ~ /Sort Method.*external/ || line ~ /"Sort Space Type"[[:space:]]*:[[:space:]]*"Disk"/) {
            printf "%s:%d: SK040-R03 Sort spilled to disk (external sort)\n", fname, NR
            hits++
        }
    }
    END {
        flush_node()
        if (!is_sql && has_plan == 1 && has_analyze == 0) {
            printf "%s:1: SK040-R07 Plan exported without ANALYZE runtime statistics\n", fname
            hits++
        }
        if (!is_sql && has_plan == 0 && hits == 0) {
            exit 2
        }
        if (hits > 0) exit 1
        exit 0
    }
    ' "$file"; then
        :
    else
        rc=$?
        if [ "$rc" -eq 2 ]; then
            echo "error: unreadable or invalid plan in '$file'" >&2
            exit 2
        fi
        found=1
    fi
done

exit "$found"
