//go:build !windows

package main

import (
	"bytes"
	"os"
	"path/filepath"
	"strings"
	"syscall"
	"testing"
	"time"
)

// A FIFO named directly must be refused from its mode, never opened:
// opening it would block until a writer appears.
func TestRunFIFORefusedWithoutHang(t *testing.T) {
	dir := t.TempDir()
	fifo := filepath.Join(dir, "pipe")
	if err := syscall.Mkfifo(fifo, 0o644); err != nil {
		t.Skipf("mkfifo unavailable: %v", err)
	}
	good := filepath.Join(dir, "good.txt")
	if err := os.WriteFile(good, []byte("good"), 0o644); err != nil {
		t.Fatal(err)
	}
	type outcome struct {
		code           int
		stdout, stderr string
	}
	done := make(chan outcome, 1)
	go func() {
		var stdout, stderr bytes.Buffer
		code := run([]string{fifo, good}, 2, &stdout, &stderr)
		done <- outcome{code, stdout.String(), stderr.String()}
	}()
	select {
	case got := <-done:
		if got.code != 1 {
			t.Fatalf("want exit 1, got %d (%s)", got.code, got.stderr)
		}
		if !strings.Contains(got.stdout, "good.txt") {
			t.Fatalf("good file not hashed: %q", got.stdout)
		}
		if !strings.Contains(got.stderr, "not a regular file") {
			t.Fatalf("FIFO refusal not reported: %q", got.stderr)
		}
	case <-time.After(10 * time.Second):
		t.Fatal("run hung on FIFO argument")
	}
}
