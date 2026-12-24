// zipfox-dupes - find duplicate files under a folder.
//
// Usage: zipfox-dupes <folder> [--min-size BYTES]
//
// Files are grouped by size first, then by a 64-bit FNV-1a hash
// (computed in parallel with std::thread), and finally confirmed
// byte-for-byte, so a hash collision can never produce a false group.
// Prints each duplicate group and the total reclaimable bytes
// (keeping one copy of each group). Hard links to the same inode
// are one copy, not several: they never count as reclaimable, and
// a group made only of hard links to a single inode is not reported
// at all. Unreadable files and folders are skipped with a warning
// on stderr; the scan is then reported as incomplete (never as
// clean) and the exit status is 1, with the totals a lower bound.
// Exit status is 0 only for a complete scan, 2 for a usage error.
// Symbolic links are not followed.

#include <algorithm>
#include <atomic>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <filesystem>
#include <fstream>
#include <iostream>
#include <map>
#include <set>
#include <string>
#include <system_error>
#include <thread>
#include <utility>
#include <vector>

#include <sys/stat.h>

namespace fs = std::filesystem;

namespace {

struct FileInfo {
    fs::path path;
    std::uintmax_t size = 0;
    std::uint64_t hash = 0;
    bool hashed = false;
    // Device + inode identify the actual file behind the path, so
    // hard links to one inode are not counted as separate copies.
    dev_t device = 0;
    ino_t inode = 0;
};

// FNV-1a 64-bit constants.
constexpr std::uint64_t kFnvOffset = 14695981039346656037ULL;
constexpr std::uint64_t kFnvPrime = 1099511628211ULL;
constexpr std::size_t kChunkSize = 64 * 1024;

bool hash_file(FileInfo &info)
{
    std::ifstream in(info.path, std::ios::binary);
    if (!in) {
        return false;
    }
    std::uint64_t hash = kFnvOffset;
    std::vector<char> buffer(kChunkSize);
    while (in) {
        in.read(buffer.data(), static_cast<std::streamsize>(buffer.size()));
        const std::streamsize got = in.gcount();
        for (std::streamsize i = 0; i < got; ++i) {
            hash ^= static_cast<unsigned char>(buffer[static_cast<std::size_t>(i)]);
            hash *= kFnvPrime;
        }
    }
    if (in.bad()) {
        return false;
    }
    info.hash = hash;
    info.hashed = true;
    return true;
}

// Hash every file in `files` using a small pool of worker threads.
// Each worker claims the next index atomically and writes only to
// that file's own slot, so no locking is needed for the results.
void hash_in_parallel(std::vector<FileInfo *> &files)
{
    if (files.empty()) {
        return;
    }
    unsigned threads = std::thread::hardware_concurrency();
    if (threads == 0) {
        threads = 4;
    }
    threads = std::min<unsigned>(threads,
                                 static_cast<unsigned>(files.size()));

    std::atomic<std::size_t> next{0};
    auto worker = [&files, &next]() {
        for (;;) {
            const std::size_t index = next.fetch_add(1);
            if (index >= files.size()) {
                return;
            }
            hash_file(*files[index]);
        }
    };

    std::vector<std::thread> pool;
    pool.reserve(threads);
    for (unsigned i = 0; i < threads; ++i) {
        pool.emplace_back(worker);
    }
    for (std::thread &thread : pool) {
        thread.join();
    }
}

// Byte-for-byte comparison. Returns false on any difference or when
// either file cannot be read (the caller warns about the skip).
bool files_identical(const fs::path &a, const fs::path &b, bool &readable)
{
    std::ifstream in_a(a, std::ios::binary);
    std::ifstream in_b(b, std::ios::binary);
    readable = static_cast<bool>(in_a) && static_cast<bool>(in_b);
    if (!readable) {
        return false;
    }
    std::vector<char> buf_a(kChunkSize);
    std::vector<char> buf_b(kChunkSize);
    for (;;) {
        in_a.read(buf_a.data(), static_cast<std::streamsize>(buf_a.size()));
        in_b.read(buf_b.data(), static_cast<std::streamsize>(buf_b.size()));
        const std::streamsize got_a = in_a.gcount();
        const std::streamsize got_b = in_b.gcount();
        if (got_a != got_b) {
            return false;
        }
        if (got_a == 0) {
            break;
        }
        if (!std::equal(buf_a.begin(), buf_a.begin() + got_a, buf_b.begin())) {
            return false;
        }
    }
    readable = !in_a.bad() && !in_b.bad();
    return readable;
}

void print_usage(const char *program)
{
    std::fprintf(stderr, "usage: %s <folder> [--min-size BYTES]\n", program);
}

bool parse_min_size(const char *text, std::uintmax_t &value)
{
    if (text[0] == '\0' || text[0] == '-') {
        return false;
    }
    char *end = nullptr;
    const unsigned long long parsed = std::strtoull(text, &end, 10);
    if (end == text || *end != '\0') {
        return false;
    }
    value = static_cast<std::uintmax_t>(parsed);
    return true;
}

}  // namespace

int main(int argc, char **argv)
{
    std::string folder;
    std::uintmax_t min_size = 1;  // empty files reclaim nothing

    for (int i = 1; i < argc; ++i) {
        const std::string arg = argv[i];
        if (arg == "--help" || arg == "-h") {
            print_usage(argv[0]);
            return 0;
        }
        if (arg == "--min-size") {
            if (i + 1 >= argc || !parse_min_size(argv[i + 1], min_size)) {
                std::fprintf(stderr, "error: --min-size needs a byte count\n");
                print_usage(argv[0]);
                return 2;
            }
            ++i;
        } else if (!arg.empty() && arg[0] == '-') {
            std::fprintf(stderr, "error: unknown option %s\n", arg.c_str());
            print_usage(argv[0]);
            return 2;
        } else if (folder.empty()) {
            folder = arg;
        } else {
            std::fprintf(stderr, "error: unexpected argument %s\n", arg.c_str());
            print_usage(argv[0]);
            return 2;
        }
    }
    if (folder.empty()) {
        print_usage(argv[0]);
        return 2;
    }

    std::error_code ec;
    if (!fs::is_directory(fs::path(folder), ec)) {
        std::fprintf(stderr, "error: %s is not a readable folder\n",
                     folder.c_str());
        return 1;
    }

    // Collect regular files, grouped by size. The walk is manual
    // (an explicit stack of folders) so an unreadable subfolder is
    // reported and skipped instead of silently pruned, and the rest
    // of the tree is still scanned.
    bool incomplete = false;
    std::map<std::uintmax_t, std::vector<FileInfo>> by_size;
    std::vector<fs::path> stack{fs::path(folder)};
    while (!stack.empty()) {
        const fs::path dir = stack.back();
        stack.pop_back();
        std::error_code dir_ec;
        fs::directory_iterator it(dir, dir_ec);
        if (dir_ec) {
            std::fprintf(stderr, "warning: cannot read folder %s: %s\n",
                         dir.string().c_str(), dir_ec.message().c_str());
            incomplete = true;
            continue;
        }
        std::vector<fs::directory_entry> entries;
        const fs::directory_iterator end;
        for (; it != end; it.increment(dir_ec)) {
            if (dir_ec) {
                std::fprintf(stderr,
                             "warning: skipping unreadable entry in %s: %s\n",
                             dir.string().c_str(),
                             dir_ec.message().c_str());
                incomplete = true;
                break;
            }
            entries.push_back(*it);
        }
        std::sort(entries.begin(), entries.end(),
                  [](const fs::directory_entry &a,
                     const fs::directory_entry &b) {
                      return a.path().string() < b.path().string();
                  });
        for (const fs::directory_entry &entry : entries) {
            std::error_code entry_ec;
            const bool is_link = entry.is_symlink(entry_ec);
            if (entry_ec) {
                std::fprintf(stderr, "warning: cannot stat %s\n",
                             entry.path().string().c_str());
                incomplete = true;
                continue;
            }
            if (is_link) {
                continue;  // never follow links; a link is not a copy
            }
            if (entry.is_directory(entry_ec)) {
                stack.push_back(entry.path());
                continue;
            }
            if (entry_ec || !entry.is_regular_file(entry_ec)) {
                if (entry_ec) {
                    std::fprintf(stderr, "warning: cannot stat %s\n",
                                 entry.path().string().c_str());
                    incomplete = true;
                }
                continue;  // FIFOs, devices, sockets: not duplicates
            }
            struct stat st {};
            if (::stat(entry.path().c_str(), &st) != 0) {
                std::fprintf(stderr, "warning: skipping unreadable file %s\n",
                             entry.path().string().c_str());
                incomplete = true;
                continue;
            }
            const std::uintmax_t size =
                static_cast<std::uintmax_t>(st.st_size);
            if (size < min_size) {
                continue;
            }
            by_size[size].push_back(
                FileInfo{entry.path(), size, 0, false, st.st_dev, st.st_ino});
        }
    }

    // Only sizes shared by at least two files can hold duplicates.
    std::vector<FileInfo *> candidates;
    for (auto &pair : by_size) {
        if (pair.second.size() < 2) {
            continue;
        }
        for (FileInfo &info : pair.second) {
            candidates.push_back(&info);
        }
    }
    hash_in_parallel(candidates);

    // Group hashed candidates by (size, hash).
    std::map<std::pair<std::uintmax_t, std::uint64_t>,
             std::vector<const FileInfo *>>
        by_hash;
    for (const FileInfo *info : candidates) {
        if (!info->hashed) {
            std::fprintf(stderr, "warning: skipping unreadable file %s\n",
                         info->path.string().c_str());
            incomplete = true;
            continue;
        }
        by_hash[{info->size, info->hash}].push_back(info);
    }

    // Confirm each hash group byte-for-byte, splitting it into true
    // duplicate groups (this also separates any hash collisions).
    struct Group {
        std::uintmax_t size;
        std::vector<std::string> paths;
        // Distinct inodes behind the paths. Reclaimable space is
        // size * (distinct - 1): deleting a hard link frees nothing.
        std::size_t distinct = 0;
        std::uintmax_t reclaimable() const {
            return distinct > 0 ? size * (distinct - 1) : 0;
        }
    };
    std::vector<Group> groups;
    for (auto &pair : by_hash) {
        std::vector<const FileInfo *> &members = pair.second;
        if (members.size() < 2) {
            continue;
        }
        std::sort(members.begin(), members.end(),
                  [](const FileInfo *a, const FileInfo *b) {
                      return a->path.string() < b->path.string();
                  });
        std::vector<std::vector<const FileInfo *>> classes;
        for (const FileInfo *member : members) {
            bool placed = false;
            for (std::vector<const FileInfo *> &cls : classes) {
                bool readable = true;
                if (files_identical(cls.front()->path, member->path,
                                    readable)) {
                    cls.push_back(member);
                    placed = true;
                    break;
                }
                if (!readable) {
                    std::fprintf(stderr,
                                 "warning: skipping unreadable file %s\n",
                                 member->path.string().c_str());
                    incomplete = true;
                    placed = true;  // drop it rather than guess
                    break;
                }
            }
            if (!placed) {
                classes.push_back({member});
            }
        }
        for (const std::vector<const FileInfo *> &cls : classes) {
            if (cls.size() < 2) {
                continue;
            }
            std::set<std::pair<dev_t, ino_t>> inodes;
            for (const FileInfo *member : cls) {
                inodes.insert({member->device, member->inode});
            }
            if (inodes.size() < 2) {
                continue;  // only hard links to one inode: no waste
            }
            Group group{pair.first.first, {}, inodes.size()};
            for (const FileInfo *member : cls) {
                group.paths.push_back(member->path.string());
            }
            groups.push_back(std::move(group));
        }
    }

    // Largest waste first, then by first path, for stable output.
    std::sort(groups.begin(), groups.end(), [](const Group &a, const Group &b) {
        const std::uintmax_t waste_a = a.reclaimable();
        const std::uintmax_t waste_b = b.reclaimable();
        if (waste_a != waste_b) {
            return waste_a > waste_b;
        }
        return a.paths.front() < b.paths.front();
    });

    std::uintmax_t reclaimable = 0;
    for (const Group &group : groups) {
        std::cout << "Duplicate group: " << group.paths.size() << " files, "
                  << group.size << " bytes each\n";
        for (const std::string &path : group.paths) {
            std::cout << "  " << path << '\n';
        }
        if (group.paths.size() != group.distinct) {
            std::cout << "  (" << group.distinct
                      << " distinct files; the rest are hard links and "
                         "reclaim nothing)\n";
        }
        reclaimable += group.reclaimable();
    }
    std::cout << "Duplicate groups: " << groups.size() << '\n';
    std::cout << "Total reclaimable bytes: " << reclaimable << '\n';
    if (incomplete) {
        std::cout << "Scan incomplete: some files or folders could not "
                     "be read, so these totals are a lower bound\n";
        std::fprintf(stderr,
                     "warning: scan incomplete; totals are a lower bound\n");
        return 1;
    }
    return 0;
}
