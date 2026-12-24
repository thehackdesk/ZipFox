// zipfox-hash prints SHA-256 hashes for files or whole folders, in
// parallel, in sha256sum-compatible format. Hash a folder before
// archiving it, then compare after extraction to prove nothing changed.
//
// Usage:
//
//	zipfox-hash [--workers N] <file-or-folder>...
//
// Symbolic links are never followed, whether they are found inside a
// folder or named directly: hashing through a link could read outside
// the folder the user pointed at. A link named directly is reported
// as skipped and makes the exit status 1. FIFOs, devices, sockets,
// and other non-regular files are refused the same way, without ever
// opening them (opening a FIFO would block). One bad path does not
// abort the run: the remaining files are still hashed, every problem
// is reported on stderr, and the exit status is 1 if anything failed
// or was skipped, 2 for a usage error, and 0 only when every named
// path was hashed cleanly.
//
// Output is sha256sum-compatible, including GNU escaping: a file name
// containing a newline, carriage return, or backslash is printed with
// a leading "\" and the special characters escaped, so the output can
// be fed back to sha256sum -c or tools/verify_release.py.
package main

import (
	"crypto/sha256"
	"encoding/hex"
	"flag"
	"fmt"
	"io"
	"os"
	"path/filepath"
	"runtime"
	"sort"
	"strings"
	"sync"
)

// maxWorkers caps the worker pool no matter what --workers asks for;
// hashing is I/O bound and more goroutines than this only add churn.
const maxWorkers = 64

type result struct {
	path string
	hash string
	err  error
}

func hashFile(path string) (string, error) {
	f, err := os.Open(path)
	if err != nil {
		return "", err
	}
	defer f.Close()
	// collect already refused non-regular files; re-check after open
	// in case the path was swapped between listing and hashing.
	info, err := f.Stat()
	if err != nil {
		return "", err
	}
	if !info.Mode().IsRegular() {
		return "", fmt.Errorf("not a regular file")
	}
	h := sha256.New()
	if _, err := io.Copy(h, f); err != nil {
		return "", err
	}
	return hex.EncodeToString(h.Sum(nil)), nil
}

// collect expands folders recursively into a sorted file list.
// Problems (missing paths, symlinks named directly, FIFOs and other
// non-regular files, unreadable folders) are collected as errors
// instead of aborting, so the caller can hash everything else and
// still report every problem. Symlinks inside a folder are skipped
// silently; a symlink named directly is an error, because the user
// asked for that path explicitly and it was not hashed.
func collect(paths []string) ([]string, []error) {
	var files []string
	var errs []error
	for _, p := range paths {
		info, err := os.Lstat(p)
		if err != nil {
			errs = append(errs, err)
			continue
		}
		switch {
		case info.Mode()&os.ModeSymlink != 0:
			errs = append(errs, fmt.Errorf("skipping symlink: %s", p))
		case info.IsDir():
			err = filepath.WalkDir(p, func(path string, d os.DirEntry, err error) error {
				if err != nil {
					errs = append(errs, err)
					if d != nil && d.IsDir() {
						return filepath.SkipDir
					}
					return nil
				}
				if d.Type().IsRegular() {
					files = append(files, path)
				}
				return nil
			})
			if err != nil {
				errs = append(errs, err)
			}
		case info.Mode().IsRegular():
			files = append(files, p)
		default:
			errs = append(errs, fmt.Errorf("not a regular file: %s", p))
		}
	}
	sort.Strings(files)
	return files, errs
}

// effectiveWorkers clamps the requested pool size to a sane range:
// at least 1, never more than the number of files, never more than
// maxWorkers however large --workers is.
func effectiveWorkers(requested, fileCount int) int {
	workers := requested
	if workers < 1 {
		workers = 1
	}
	if workers > maxWorkers {
		workers = maxWorkers
	}
	if fileCount > 0 && workers > fileCount {
		workers = fileCount
	}
	return workers
}

func hashAll(files []string, workers int) []result {
	workers = effectiveWorkers(workers, len(files))
	jobs := make(chan string)
	results := make(chan result)
	var wg sync.WaitGroup
	for i := 0; i < workers; i++ {
		wg.Add(1)
		go func() {
			defer wg.Done()
			for path := range jobs {
				hash, err := hashFile(path)
				results <- result{path: path, hash: hash, err: err}
			}
		}()
	}
	go func() {
		for _, f := range files {
			jobs <- f
		}
		close(jobs)
		wg.Wait()
		close(results)
	}()
	var out []result
	for r := range results {
		out = append(out, r)
	}
	sort.Slice(out, func(i, j int) bool { return out[i].path < out[j].path })
	return out
}

// formatLine renders one sha256sum-compatible output line. Names
// containing a backslash, newline, or carriage return use the GNU
// escaped form: a leading "\" and \n / \r / \\ escapes, so the line
// stays a single line and round-trips through sha256sum -c.
func formatLine(hash, path string) string {
	if !strings.ContainsAny(path, "\\\n\r") {
		return fmt.Sprintf("%s  %s\n", hash, path)
	}
	escaped := strings.NewReplacer(
		`\`, `\\`,
		"\n", `\n`,
		"\r", `\r`,
	).Replace(path)
	return fmt.Sprintf("\\%s  %s\n", hash, escaped)
}

func run(paths []string, workers int, stdout, stderr io.Writer) int {
	files, errs := collect(paths)
	failed := false
	for _, err := range errs {
		fmt.Fprintln(stderr, "error:", err)
		failed = true
	}
	if len(files) == 0 {
		if !failed {
			fmt.Fprintln(stderr, "error: no regular files found")
		}
		return 1
	}
	for _, r := range hashAll(files, workers) {
		if r.err != nil {
			fmt.Fprintln(stderr, "error:", r.path, r.err)
			failed = true
			continue
		}
		fmt.Fprint(stdout, formatLine(r.hash, r.path))
	}
	if failed {
		return 1
	}
	return 0
}

func main() {
	workers := flag.Int("workers", runtime.NumCPU(), "parallel hashing workers")
	flag.Usage = func() {
		fmt.Fprintln(os.Stderr, "Usage: zipfox-hash [--workers N] <file-or-folder>...")
		flag.PrintDefaults()
	}
	flag.Parse()
	if flag.NArg() == 0 || *workers < 1 {
		flag.Usage()
		os.Exit(2)
	}
	os.Exit(run(flag.Args(), *workers, os.Stdout, os.Stderr))
}
