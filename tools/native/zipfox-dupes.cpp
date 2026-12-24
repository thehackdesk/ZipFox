// zipfox-dupes - find duplicate files under a folder.
//
// Usage: zipfox-dupes <folder> [--min-size BYTES]
//
// Files are grouped by size first, then by a 64-bit FNV-1a hash
// (computed in parallel with std::thread), and finally confirmed
// byte-for-byte, so a hash collision can never produce a false group.
// Prints each duplicate group and the total reclaimable bytes
// (keeping one copy of each group). Unreadable files are skipped
// with a warning on stderr. Symbolic links are not followed.

#include <algorithm>
#include <atomic>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <filesystem>
#include <fstream>
#include <iostream>
#include <map>
#include <string>
#include <system_error>
#include <thread>
#include <utility>
#include <vector>

namespace fs = std::filesystem;

namespace {

struct FileInfo {
    fs::path path;
    std::uintmax_t size = 0;
    std::uint64_t hash = 0;
    bool hashed = false;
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

    // Collect regular files, grouped by size.
    std::map<std::uintmax_t, std::vector<FileInfo>> by_size;
    fs::recursive_directory_iterator it(
        fs::path(folder), fs::directory_options::skip_permission_denied, ec);
    if (ec) {
        std::fprintf(stderr, "warning: cannot read %s: %s\n", folder.c_str(),
                     ec.message().c_str());
    }
    const fs::recursive_directory_iterator end;
    for (; it != end; it.increment(ec)) {
        if (ec) {
            std::fprintf(stderr, "warning: skipping unreadable entry: %s\n",
                         ec.message().c_str());
            ec.clear();
            continue;
        }
        const fs::directory_entry &entry = *it;
        std::error_code entry_ec;
        if (entry.is_symlink(entry_ec) || entry_ec) {
            continue;  // never follow links; a link is not a second copy
        }
        if (!entry.is_regular_file(entry_ec) || entry_ec) {
            continue;
        }
        const std::uintmax_t size = entry.file_size(entry_ec);
        if (entry_ec) {
            std::fprintf(stderr, "warning: skipping unreadable file %s\n",
                         entry.path().string().c_str());
            continue;
        }
        if (size < min_size) {
            continue;
        }
        by_size[size].push_back(FileInfo{entry.path(), size, 0, false});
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
            continue;
        }
        by_hash[{info->size, info->hash}].push_back(info);
    }

    // Confirm each hash group byte-for-byte, splitting it into true
    // duplicate groups (this also separates any hash collisions).
    struct Group {
        std::uintmax_t size;
        std::vector<std::string> paths;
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
            Group group{pair.first.first, {}};
            for (const FileInfo *member : cls) {
                group.paths.push_back(member->path.string());
            }
            groups.push_back(std::move(group));
        }
    }

    // Largest waste first, then by first path, for stable output.
    std::sort(groups.begin(), groups.end(), [](const Group &a, const Group &b) {
        const std::uintmax_t waste_a = a.size * (a.paths.size() - 1);
        const std::uintmax_t waste_b = b.size * (b.paths.size() - 1);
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
        reclaimable += group.size * (group.paths.size() - 1);
    }
    std::cout << "Duplicate groups: " << groups.size() << '\n';
    std::cout << "Total reclaimable bytes: " << reclaimable << '\n';
    return 0;
}
