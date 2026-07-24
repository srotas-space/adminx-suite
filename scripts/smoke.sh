#!/usr/bin/env bash
# Full-stack smoke test for one running adminx-demo instance.
# Usage: smoke.sh <base_url> <jar_file>
# Exercises: login -> create -> attach(multipart) -> serve(byte-match)
#            -> audit recorded -> detach -> delete(purge). Backend-agnostic:
# the post id is scraped from the page, so it works for SQLite ints and Mongo
# ObjectIds alike.
set -u
B="$1"; JAR="$2"
pass=0; fail=0
ok()   { echo "  ✓ $1"; pass=$((pass+1)); }
bad()  { echo "  ✗ $1"; fail=$((fail+1)); }
tok()  { curl -s -b "$JAR" -c "$JAR" "$1" | grep -o 'name="_csrf" value="[^"]*"' | head -1 | sed 's/.*value="//;s/"//'; }

# 1. login
C=$(curl -s -c "$JAR" "$B/login" | grep -o 'name="_csrf" value="[^"]*"' | sed 's/.*value="//;s/"//')
code=$(curl -s -b "$JAR" -c "$JAR" -X POST "$B/login" --data-urlencode "email=admin@demo.io" --data-urlencode "password=adminpassword" --data-urlencode "_csrf=$C" -o /dev/null -w "%{http_code}")
[ "$code" = "303" ] && ok "login ($code)" || { bad "login ($code)"; echo "RESULT $pass/$fail"; exit 1; }

# 2. create a post
C=$(tok "$B/posts/new")
code=$(curl -s -b "$JAR" -c "$JAR" -X POST "$B/posts/create" --data-urlencode "title=Smoke $(basename $JAR)" --data-urlencode "body=matrix test" --data-urlencode "published=true" --data-urlencode "_csrf=$C" -o /dev/null -w "%{http_code}")
[ "$code" = "303" ] && ok "create post ($code)" || bad "create post ($code)"

# 3. discover a post id from the list page
ID=$(curl -s -b "$JAR" "$B/posts/list" | grep -oE 'posts/view/[A-Za-z0-9]+' | head -1 | sed 's#posts/view/##')
[ -n "$ID" ] && ok "found post id: $ID" || { bad "no post id on list page"; echo "RESULT $pass/$fail"; exit 1; }

# 4. attach a cover image (multipart; csrf as text part)
C=$(tok "$B/posts/view/$ID")
code=$(curl -s -b "$JAR" -c "$JAR" -X POST "$B/posts/$ID/attach/cover" -F "_csrf=$C" -F "file=@px.png;type=image/png" -o /dev/null -w "%{http_code}")
[ "$code" = "303" ] && ok "attach cover ($code)" || bad "attach cover ($code)"

# 5. serve it back, byte-identical
curl -s -b "$JAR" "$B/posts/$ID/blob/cover" -o "out_$(basename $JAR).png" -w ""
ct=$(curl -s -b "$JAR" "$B/posts/$ID/blob/cover" -o /dev/null -w "%{content_type}")
if cmp -s px.png "out_$(basename $JAR).png"; then ok "serve byte-identical (type=$ct)"; else bad "serve mismatch (type=$ct)"; fi

# 6. audit recorded the create (viewer page lists this post's events)
hits=$(curl -s -b "$JAR" "$B/adminx-audit-versions/list?item_id=$ID" | grep -c "posts")
[ "$hits" -gt 0 ] && ok "audit shows events for post $ID" || bad "audit has no events for post $ID"

# 7. detach
C=$(tok "$B/posts/view/$ID")
code=$(curl -s -b "$JAR" -X POST "$B/posts/$ID/detach/cover" --data-urlencode "_csrf=$C" -o /dev/null -w "%{http_code}")
[ "$code" = "303" ] && ok "detach ($code)" || bad "detach ($code)"

# 8. re-attach then delete the post -> should purge
C=$(tok "$B/posts/view/$ID"); curl -s -b "$JAR" -c "$JAR" -X POST "$B/posts/$ID/attach/cover" -F "_csrf=$C" -F "file=@px.png;type=image/png" -o /dev/null
C=$(tok "$B/posts/list")
code=$(curl -s -b "$JAR" -X POST "$B/posts/$ID/delete" --data-urlencode "_csrf=$C" -o /dev/null -w "%{http_code}")
[ "$code" = "303" ] && ok "delete post ($code)" || bad "delete post ($code)"
# gone from list?
still=$(curl -s -b "$JAR" "$B/posts/list" | grep -c "posts/view/$ID")
[ "$still" = "0" ] && ok "post removed from list" || bad "post still listed"

echo "RESULT ${pass} passed, ${fail} failed"
[ "$fail" = "0" ]
