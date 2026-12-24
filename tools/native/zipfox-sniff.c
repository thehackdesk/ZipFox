/*
 * zipfox-sniff - identify files by their magic bytes, not their names.
 *
 * Usage: zipfox-sniff <file> [file ...]
 *        zipfox-sniff --help
 *
 * Prints one line per file: "<path>: <FORMAT>"
 * When a known extension disagrees with the detected format, an extra
 * warning line follows. Only regular files are sniffed: a FIFO,
 * device, socket, or folder is refused from its stat() result
 * without being opened (opening a FIFO would block until a writer
 * appears). A symbolic link to a regular file is followed. Exit
 * status is 0 when every file was readable (or for --help), 1 when
 * any file could not be read or is not a regular file, and 2 for a
 * usage error. "--" ends option handling, so a file literally named
 * "--help" can be sniffed as: zipfox-sniff -- --help
 *
 * Only the file header is read; this never decompresses or validates
 * the rest of the file.
 */

#define _POSIX_C_SOURCE 200809L

#include <ctype.h>
#include <errno.h>
#include <stddef.h>
#include <stdio.h>
#include <string.h>
#include <sys/stat.h>

/* Enough for the TAR "ustar" marker at offset 257. */
#define HEADER_SIZE 512

typedef enum {
    FORMAT_UNKNOWN,
    FORMAT_ZIP,
    FORMAT_7Z,
    FORMAT_GZIP,
    FORMAT_TAR,
    FORMAT_RAR,
    FORMAT_ZSTANDARD,
    FORMAT_XZ,
    FORMAT_BZIP2,
    FORMAT_PE,
    FORMAT_ELF,
    FORMAT_PNG,
    FORMAT_PDF
} format_t;

static const char *format_name(format_t format)
{
    switch (format) {
    case FORMAT_ZIP:       return "ZIP";
    case FORMAT_7Z:        return "7Z";
    case FORMAT_GZIP:      return "GZIP";
    case FORMAT_TAR:       return "TAR";
    case FORMAT_RAR:       return "RAR";
    case FORMAT_ZSTANDARD: return "Zstandard";
    case FORMAT_XZ:        return "XZ";
    case FORMAT_BZIP2:     return "BZIP2";
    case FORMAT_PE:        return "PE";
    case FORMAT_ELF:       return "ELF";
    case FORMAT_PNG:       return "PNG";
    case FORMAT_PDF:       return "PDF";
    case FORMAT_UNKNOWN:   return "unknown";
    }
    return "unknown";
}

/* True when buf[0..len) starts with the given byte sequence. */
static int starts_with(const unsigned char *buf, size_t len,
                       const unsigned char *magic, size_t magic_len)
{
    return len >= magic_len && memcmp(buf, magic, magic_len) == 0;
}

static format_t detect_format(const unsigned char *buf, size_t len)
{
    static const unsigned char zip_local[]  = {0x50, 0x4B, 0x03, 0x04};
    static const unsigned char zip_empty[]  = {0x50, 0x4B, 0x05, 0x06};
    static const unsigned char zip_span[]   = {0x50, 0x4B, 0x07, 0x08};
    static const unsigned char seven_zip[]  = {0x37, 0x7A, 0xBC, 0xAF, 0x27, 0x1C};
    static const unsigned char gzip_magic[] = {0x1F, 0x8B};
    static const unsigned char rar_magic[]  = {0x52, 0x61, 0x72, 0x21, 0x1A, 0x07};
    static const unsigned char zstd_magic[] = {0x28, 0xB5, 0x2F, 0xFD};
    static const unsigned char xz_magic[]   = {0xFD, 0x37, 0x7A, 0x58, 0x5A, 0x00};
    static const unsigned char elf_magic[]  = {0x7F, 0x45, 0x4C, 0x46};
    static const unsigned char png_magic[]  = {0x89, 0x50, 0x4E, 0x47,
                                               0x0D, 0x0A, 0x1A, 0x0A};
    static const unsigned char pdf_magic[]  = {'%', 'P', 'D', 'F', '-'};

    if (starts_with(buf, len, zip_local, sizeof zip_local) ||
        starts_with(buf, len, zip_empty, sizeof zip_empty) ||
        starts_with(buf, len, zip_span, sizeof zip_span)) {
        return FORMAT_ZIP;
    }
    if (starts_with(buf, len, seven_zip, sizeof seven_zip)) {
        return FORMAT_7Z;
    }
    if (starts_with(buf, len, gzip_magic, sizeof gzip_magic)) {
        return FORMAT_GZIP;
    }
    /* RAR 4.x ends the signature with 0x00, RAR 5.x with 0x01 0x00;
       the first six bytes are shared. */
    if (starts_with(buf, len, rar_magic, sizeof rar_magic)) {
        return FORMAT_RAR;
    }
    if (starts_with(buf, len, zstd_magic, sizeof zstd_magic)) {
        return FORMAT_ZSTANDARD;
    }
    /* Zstandard skippable frames: 0x184D2A50..0x184D2A5F, little-endian. */
    if (len >= 4 && buf[0] >= 0x50 && buf[0] <= 0x5F &&
        buf[1] == 0x2A && buf[2] == 0x4D && buf[3] == 0x18) {
        return FORMAT_ZSTANDARD;
    }
    if (starts_with(buf, len, xz_magic, sizeof xz_magic)) {
        return FORMAT_XZ;
    }
    /* BZIP2: "BZh" followed by a block-size digit '1'..'9'. */
    if (len >= 4 && buf[0] == 'B' && buf[1] == 'Z' && buf[2] == 'h' &&
        buf[3] >= '1' && buf[3] <= '9') {
        return FORMAT_BZIP2;
    }
    /* TAR: "ustar" at offset 257 (POSIX ustar and GNU tar both use it). */
    if (len >= 262 && memcmp(buf + 257, "ustar", 5) == 0) {
        return FORMAT_TAR;
    }
    if (starts_with(buf, len, elf_magic, sizeof elf_magic)) {
        return FORMAT_ELF;
    }
    if (starts_with(buf, len, png_magic, sizeof png_magic)) {
        return FORMAT_PNG;
    }
    if (starts_with(buf, len, pdf_magic, sizeof pdf_magic)) {
        return FORMAT_PDF;
    }
    /* PE executables (and older DOS executables) start with "MZ". */
    if (len >= 2 && buf[0] == 'M' && buf[1] == 'Z') {
        return FORMAT_PE;
    }
    return FORMAT_UNKNOWN;
}

/* Case-insensitive comparison of an extension (without the dot). */
static int ext_equals(const char *ext, const char *word)
{
    while (*ext != '\0' && *word != '\0') {
        if (tolower((unsigned char)*ext) != tolower((unsigned char)*word)) {
            return 0;
        }
        ext++;
        word++;
    }
    return *ext == '\0' && *word == '\0';
}

struct ext_rule {
    const char *ext;
    format_t format;
};

/*
 * Format a known extension claims. Compound names such as ".tar.gz"
 * resolve through their last extension (".gz" -> GZIP), which is the
 * outermost container and therefore what the magic bytes show.
 * ZIP-based containers (jar, apk, epub, Office/OpenDocument files)
 * really are ZIP files, so they map to ZIP and raise no warning.
 */
static const struct ext_rule ext_rules[] = {
    {"zip", FORMAT_ZIP},       {"jar", FORMAT_ZIP},
    {"apk", FORMAT_ZIP},       {"epub", FORMAT_ZIP},
    {"docx", FORMAT_ZIP},      {"xlsx", FORMAT_ZIP},
    {"pptx", FORMAT_ZIP},      {"odt", FORMAT_ZIP},
    {"ods", FORMAT_ZIP},       {"odp", FORMAT_ZIP},
    {"7z", FORMAT_7Z},
    {"gz", FORMAT_GZIP},       {"gzip", FORMAT_GZIP},
    {"tgz", FORMAT_GZIP},
    {"tar", FORMAT_TAR},
    {"rar", FORMAT_RAR},
    {"zst", FORMAT_ZSTANDARD}, {"zstd", FORMAT_ZSTANDARD},
    {"xz", FORMAT_XZ},
    {"bz2", FORMAT_BZIP2},     {"bz", FORMAT_BZIP2},
    {"tbz2", FORMAT_BZIP2},    {"tbz", FORMAT_BZIP2},
    {"exe", FORMAT_PE},        {"dll", FORMAT_PE},
    {"sys", FORMAT_PE},
    {"elf", FORMAT_ELF},       {"so", FORMAT_ELF},
    {"o", FORMAT_ELF},
    {"png", FORMAT_PNG},
    {"pdf", FORMAT_PDF},
};

/* Format implied by the path's extension, or FORMAT_UNKNOWN when the
 * extension is missing or not one we know. */
static format_t extension_format(const char *path)
{
    const char *base = strrchr(path, '/');
    const char *dot;

    base = (base != NULL) ? base + 1 : path;
    dot = strrchr(base, '.');
    if (dot == NULL || dot == base || dot[1] == '\0') {
        return FORMAT_UNKNOWN;
    }
    for (size_t i = 0; i < sizeof ext_rules / sizeof ext_rules[0]; i++) {
        if (ext_equals(dot + 1, ext_rules[i].ext)) {
            return ext_rules[i].format;
        }
    }
    return FORMAT_UNKNOWN;
}

static void print_usage(FILE *out, const char *program)
{
    fprintf(out, "usage: %s <file> [file ...]\n", program);
    fprintf(out, "       %s --help\n", program);
    fprintf(out, "Identify files by magic bytes. Only regular files "
                 "are read;\nFIFOs, devices, and folders are refused "
                 "without opening them.\n");
}

int main(int argc, char **argv)
{
    int status = 0;
    int files = 0;
    int options_done = 0;

    if (argc < 2) {
        print_usage(stderr, argv[0]);
        return 2;
    }

    for (int i = 1; i < argc; i++) {
        const char *path = argv[i];
        unsigned char header[HEADER_SIZE];
        struct stat st;
        FILE *file;
        size_t len;
        format_t detected;
        format_t claimed;

        if (!options_done && strcmp(path, "--") == 0) {
            options_done = 1;
            continue;
        }
        if (!options_done &&
            (strcmp(path, "--help") == 0 || strcmp(path, "-h") == 0)) {
            print_usage(stdout, argv[0]);
            return 0;
        }
        files++;

        /* Refuse anything that is not a regular file before opening
         * it: opening a FIFO blocks, and a device could be anything.
         * stat() follows symbolic links, so a link to a regular
         * file is sniffed normally. */
        if (stat(path, &st) != 0) {
            fprintf(stderr, "%s: cannot stat file: %s\n",
                    path, strerror(errno));
            status = 1;
            continue;
        }
        if (!S_ISREG(st.st_mode)) {
            fprintf(stderr, "%s: not a regular file, refusing to open\n",
                    path);
            status = 1;
            continue;
        }

        file = fopen(path, "rb");
        if (file == NULL) {
            fprintf(stderr, "%s: cannot open file: %s\n",
                    path, strerror(errno));
            status = 1;
            continue;
        }
        len = fread(header, 1, sizeof header, file);
        if (len == 0 && ferror(file)) {
            fprintf(stderr, "%s: cannot read file\n", path);
            fclose(file);
            status = 1;
            continue;
        }
        fclose(file);

        detected = detect_format(header, len);
        printf("%s: %s\n", path, format_name(detected));

        claimed = extension_format(path);
        if (claimed != FORMAT_UNKNOWN && claimed != detected) {
            printf("warning: %s: extension suggests %s but content is %s\n",
                   path, format_name(claimed), format_name(detected));
        }
    }

    if (files == 0) {
        print_usage(stderr, argv[0]);
        return 2;
    }
    return status;
}
