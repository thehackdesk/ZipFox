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
