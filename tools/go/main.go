// zipfox-hash prints SHA-256 hashes for files or whole folders, in
// parallel, in sha256sum-compatible format. Hash a folder before
// archiving it, then compare after extraction to prove nothing changed.
//
// Usage:
//
//	zipfox-hash [--workers N] <file-or-folder>...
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
	"sync"
)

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
	h := sha256.New()
	if _, err := io.Copy(h, f); err != nil {
		return "", err
	}
	return hex.EncodeToString(h.Sum(nil)), nil
}

// collect expands folders recursively into a sorted file list.
// Symlinks are skipped: hashing through a link could read outside
// the folder the user pointed at.
func collect(paths []string) ([]string, error) {
	var files []string
	for _, p := range paths {
		info, err := os.Lstat(p)
		if err != nil {
			return nil, err
		}
		if !info.IsDir() {
			files = append(files, p)
			continue
		}
		err = filepath.WalkDir(p, func(path string, d os.DirEntry, err error) error {
			if err != nil {
				return err
			}
			if d.Type().IsRegular() {
				files = append(files, path)
			}
			return nil
		})
		if err != nil {
			return nil, err
		}
	}
	sort.Strings(files)
	return files, nil
}

func hashAll(files []string, workers int) []result {
	if workers < 1 {
		workers = 1
	}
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

func run(paths []string, workers int, stdout, stderr io.Writer) int {
	files, err := collect(paths)
	if err != nil {
		fmt.Fprintln(stderr, "error:", err)
		return 1
	}
	if len(files) == 0 {
		fmt.Fprintln(stderr, "error: no regular files found")
		return 1
	}
	failed := false
	for _, r := range hashAll(files, workers) {
		if r.err != nil {
			fmt.Fprintln(stderr, "error:", r.path, r.err)
			failed = true
			continue
		}
		fmt.Fprintf(stdout, "%s  %s\n", r.hash, r.path)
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
	if flag.NArg() == 0 {
		flag.Usage()
		os.Exit(2)
	}
	os.Exit(run(flag.Args(), *workers, os.Stdout, os.Stderr))
}
