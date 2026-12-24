package main

import (
	"bytes"
	"os"
	"path/filepath"
	"strings"
	"testing"
)

func TestHashKnownContent(t *testing.T) {
	dir := t.TempDir()
	p := filepath.Join(dir, "hello.txt")
	if err := os.WriteFile(p, []byte("hello zipfox\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	got, err := hashFile(p)
	if err != nil {
		t.Fatal(err)
	}
	// SHA-256 of "hello zipfox\n", computed independently.
	const want = "623a30eea5a9fb3cf55bae006e99574c379351607e524602186c9eebd579a4b1"
	if got != want {
		t.Fatalf("hash %q, want %q", got, want)
	}
	again, err := hashFile(p)
	if err != nil || again != got {
		t.Fatalf("hash not stable: %q vs %q (%v)", got, again, err)
	}
}

func TestRunFolderSortedAndSkipsSymlink(t *testing.T) {
	dir := t.TempDir()
	for name, body := range map[string]string{"b.txt": "b", "a.txt": "a"} {
		if err := os.WriteFile(filepath.Join(dir, name), []byte(body), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	_ = os.Symlink(filepath.Join(dir, "a.txt"), filepath.Join(dir, "link.txt"))
	var stdout, stderr bytes.Buffer
	if code := run([]string{dir}, 2, &stdout, &stderr); code != 0 {
		t.Fatalf("exit %d, stderr %s", code, stderr.String())
	}
	lines := strings.Split(strings.TrimSpace(stdout.String()), "\n")
	if len(lines) != 2 {
		t.Fatalf("want 2 lines, got %d: %q", len(lines), stdout.String())
	}
	if !strings.HasSuffix(lines[0], "a.txt") || !strings.HasSuffix(lines[1], "b.txt") {
		t.Fatalf("output not sorted: %q", stdout.String())
	}
}

func TestRunMissingPathFails(t *testing.T) {
	var stdout, stderr bytes.Buffer
	if code := run([]string{filepath.Join(t.TempDir(), "nope")}, 1, &stdout, &stderr); code != 1 {
		t.Fatalf("want exit 1, got %d", code)
	}
}

func TestRunTopLevelSymlinkSkipped(t *testing.T) {
	dir := t.TempDir()
	real := filepath.Join(dir, "real.txt")
	if err := os.WriteFile(real, []byte("real"), 0o644); err != nil {
		t.Fatal(err)
	}
	link := filepath.Join(dir, "link.txt")
	if err := os.Symlink(real, link); err != nil {
		t.Skipf("symlinks unavailable: %v", err)
	}
	var stdout, stderr bytes.Buffer
	code := run([]string{link, real}, 2, &stdout, &stderr)
	if code != 1 {
		t.Fatalf("want exit 1 for skipped symlink, got %d (%s)", code, stderr.String())
	}
	if strings.Contains(stdout.String(), "link.txt") {
		t.Fatalf("symlink was hashed: %q", stdout.String())
	}
	if !strings.Contains(stdout.String(), "real.txt") {
		t.Fatalf("real file not hashed: %q", stdout.String())
	}
	if !strings.Contains(stderr.String(), "skipping symlink") {
		t.Fatalf("no symlink warning: %q", stderr.String())
	}
}

func TestRunBadPathDoesNotAbort(t *testing.T) {
	dir := t.TempDir()
	good := filepath.Join(dir, "good.txt")
	if err := os.WriteFile(good, []byte("good"), 0o644); err != nil {
		t.Fatal(err)
	}
	var stdout, stderr bytes.Buffer
	code := run([]string{filepath.Join(dir, "missing.txt"), good}, 2, &stdout, &stderr)
	if code != 1 {
		t.Fatalf("want exit 1, got %d", code)
	}
	if !strings.Contains(stdout.String(), "good.txt") {
		t.Fatalf("good file not hashed after bad path: %q", stdout.String())
	}
	if !strings.Contains(stderr.String(), "missing.txt") {
		t.Fatalf("bad path not reported: %q", stderr.String())
	}
}

func TestEffectiveWorkersCap(t *testing.T) {
	cases := []struct{ requested, files, want int }{
		{0, 10, 1},
		{-5, 10, 1},
		{4, 10, 4},
		{100, 3, 3},
		{1000000, 1000000, maxWorkers},
		{1000000, 2, 2},
	}
	for _, c := range cases {
		if got := effectiveWorkers(c.requested, c.files); got != c.want {
			t.Errorf("effectiveWorkers(%d, %d) = %d, want %d",
				c.requested, c.files, got, c.want)
		}
	}
}

func TestHashAllHugeWorkerCount(t *testing.T) {
	dir := t.TempDir()
	var files []string
	for _, name := range []string{"a.txt", "b.txt"} {
		p := filepath.Join(dir, name)
		if err := os.WriteFile(p, []byte(name), 0o644); err != nil {
			t.Fatal(err)
		}
		files = append(files, p)
	}
	results := hashAll(files, 1000000)
	if len(results) != 2 {
		t.Fatalf("want 2 results, got %d", len(results))
	}
	for _, r := range results {
		if r.err != nil || r.hash == "" {
			t.Fatalf("bad result %+v", r)
		}
	}
}

func TestFormatLineEscapesSpecialNames(t *testing.T) {
	if got, want := formatLine("abc", "plain.txt"), "abc  plain.txt\n"; got != want {
		t.Fatalf("plain line %q, want %q", got, want)
	}
	got := formatLine("abc", "line\nbreak\\back.txt")
	want := "\\abc  line\\nbreak\\\\back.txt\n"
	if got != want {
		t.Fatalf("escaped line %q, want %q", got, want)
	}
}

func TestRunNewlineFilenameEscaped(t *testing.T) {
	dir := t.TempDir()
	p := filepath.Join(dir, "line\nbreak.txt")
	if err := os.WriteFile(p, []byte("x"), 0o644); err != nil {
		t.Skipf("newline file names unavailable: %v", err)
	}
	var stdout, stderr bytes.Buffer
	if code := run([]string{p}, 1, &stdout, &stderr); code != 0 {
		t.Fatalf("exit %d, stderr %s", code, stderr.String())
	}
	out := stdout.String()
	if strings.Count(out, "\n") != 1 {
		t.Fatalf("output must be one line, got %q", out)
	}
	if !strings.HasPrefix(out, "\\") || !strings.Contains(out, `line\nbreak.txt`) {
		t.Fatalf("output not GNU-escaped: %q", out)
	}
}
