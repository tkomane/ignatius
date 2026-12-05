// Test transport for the guided-command driver. Only ConPTY bytes reach stdout.
#ifndef _WIN32_WINNT
#define _WIN32_WINNT 0x0A00
#endif
#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include <windows.h>
#include <process.h>

#include <algorithm>
#include <array>
#include <cstdio>
#include <filesystem>
#include <memory>
#include <stdexcept>
#include <string>
#include <utility>
#include <vector>

namespace {
namespace fs = std::filesystem;
constexpr DWORD failure_exit = 125;

void check(BOOL ok, const char* stage) {
    if (!ok) {
        const DWORD error = GetLastError();
        throw std::runtime_error(std::string(stage) + " (Windows error " + std::to_string(error) + ")");
    }
}

struct Close {
    void operator()(HANDLE h) const noexcept { CloseHandle(h); }
};
using Handle = std::unique_ptr<void, Close>;

struct Console {
    HPCON value{};
    void close() noexcept {
        if (value) ClosePseudoConsole(std::exchange(value, nullptr));
    }
    ~Console() { close(); }
};

struct Pipe {
    Handle read, write;
    Pipe() {
        HANDLE r{}, w{};
        check(CreatePipe(&r, &w, nullptr, 0), "create anonymous pipe");
        read.reset(r);
        write.reset(w);
    }
};

class Attributes {
    std::vector<unsigned char> bytes_;
public:
    LPPROC_THREAD_ATTRIBUTE_LIST list;
    explicit Attributes(DWORD count) {
        SIZE_T size{};
        InitializeProcThreadAttributeList(nullptr, count, 0, &size);
        if (!size) throw std::runtime_error("size process attributes");
        bytes_.resize(size);
        list = reinterpret_cast<LPPROC_THREAD_ATTRIBUTE_LIST>(bytes_.data());
        check(InitializeProcThreadAttributeList(list, count, 0, &size), "initialize process attributes");
    }
    Attributes(const Attributes&) = delete;
    Attributes& operator=(const Attributes&) = delete;
    ~Attributes() { DeleteProcThreadAttributeList(list); }
    void set(DWORD_PTR attribute, void* value, SIZE_T size) {
        check(UpdateProcThreadAttribute(list, 0, attribute, value, size, nullptr, nullptr),
              "set process attribute");
    }
};

// Quote each CRT argument, including embedded quotes and trailing backslashes.
std::wstring command(const std::vector<std::wstring>& arguments) {
    std::wstring line;
    for (const auto& arg : arguments) {
        if (!line.empty()) line += L' ';
        line += L'"';
        size_t slashes = 0;
        for (wchar_t c : arg) {
            if (c == L'\\') { ++slashes; continue; }
            line.append(c == L'"' ? 2 * slashes + 1 : slashes, L'\\');
            slashes = 0;
            line += c;
        }
        line.append(2 * slashes, L'\\');
        line += L'"';
    }
    return line;
}

std::vector<wchar_t> environment(const fs::path& root) {
    wchar_t windows[MAX_PATH]{};
    const UINT n = GetWindowsDirectoryW(windows, MAX_PATH);
    if (!n || n >= MAX_PATH) throw std::runtime_error("resolve Windows system directory");
    // Sorted Unicode environment block. No runner credentials, user config or passfile.
    const std::vector<std::wstring> vars{
        L"APPDATA=" + root.native(),
        L"IGNATIUS_CONFIG_DIR=" + (root / L"config").native(),
        L"IGNATIUS_DATA_DIR=" + (root / L"data").native(),
        L"IGNATIUS_NO_SETUP=1",
        L"LOCALAPPDATA=" + root.native(),
        L"NO_COLOR=1",
        L"PGPASSFILE=" + (root / L"absent-passfile").native(),
        L"SystemRoot=" + std::wstring(windows),
        L"TEMP=" + root.native(), L"TERM=xterm-256color", L"TMP=" + root.native(),
        L"USERPROFILE=" + root.native()
    };
    std::vector<wchar_t> block;
    for (const auto& var : vars) {
        block.insert(block.end(), var.begin(), var.end());
        block.push_back(0);
    }
    block.push_back(0);
    return block;
}

Handle launch(const std::vector<std::wstring>& args, const fs::path& root,
              STARTUPINFOEXW& info, bool inherit) {
    auto line = command(args);
    auto env = environment(root);
    PROCESS_INFORMATION pi{};
    info.StartupInfo.cb = sizeof(info);
    check(CreateProcessW(args.front().c_str(), line.data(), nullptr, nullptr, inherit,
                         EXTENDED_STARTUPINFO_PRESENT | CREATE_UNICODE_ENVIRONMENT,
                         env.data(), root.c_str(), &info.StartupInfo, &pi), "launch process");
    CloseHandle(pi.hThread);
    return Handle(pi.hProcess);
}

void write_bytes(HANDLE to, const char* bytes, DWORD size) {
    while (size) {
        DWORD written{};
        check(WriteFile(to, bytes, size, &written, nullptr), "write pipe or transcript");
        if (!written) throw std::runtime_error("zero-byte write");
        bytes += written;
        size -= written;
    }
}

unsigned __stdcall drain(void* raw) noexcept {
    Handle from(raw); // Thread owns its endpoint even during worker unwinding.
    try {
        constexpr DWORD limit = 4 * 1024 * 1024;
        DWORD total = 0;
        char bytes[8192];
        for (;;) {
            DWORD n{};
            if (!ReadFile(from.get(), bytes, sizeof(bytes), &n, nullptr)) {
                const DWORD error = GetLastError();
                if (error == ERROR_BROKEN_PIPE) return 0;
                throw std::runtime_error("read ConPTY output (Windows error " + std::to_string(error) + ")");
            }
            if (!n) return 0;
            if (n > limit - total) throw std::runtime_error("ConPTY output exceeded 4 MiB");
            total += n;
            write_bytes(GetStdHandle(STD_OUTPUT_HANDLE), bytes, n);
        }
    } catch (const std::exception& e) {
        std::fprintf(stderr, "ConPTY output: %s\n", e.what());
        return failure_exit;
    }
}

DWORD remaining(ULONGLONG deadline) {
    const auto now = GetTickCount64();
    return now < deadline ? static_cast<DWORD>(deadline - now) : 0;
}

void expect_exit(HANDLE process, const char* stage) {
    DWORD code{};
    check(GetExitCodeProcess(process, &code), "read process exit code");
    if (code) throw std::runtime_error(std::string(stage) + " returned " + std::to_string(code));
}

void worker(const fs::path& exe, const fs::path& root) {
    const auto deadline = GetTickCount64() + 50000;
    Pipe input, output;
    Console console;
    const HRESULT result = CreatePseudoConsole({120, 32}, input.read.get(), output.write.get(), 0, &console.value);
    if (FAILED(result)) throw std::runtime_error("create pseudoconsole (HRESULT " + std::to_string(result) + ")");
    const auto thread = _beginthreadex(nullptr, 0, drain, output.read.get(), 0, nullptr);
    if (!thread) throw std::runtime_error("start ConPTY output drain");
    Handle reader(reinterpret_cast<HANDLE>(thread));
    (void)output.read.release(); // Ownership transferred at thread creation.

    Attributes attributes(1);
    attributes.set(PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE, console.value, sizeof(console.value));
    STARTUPINFOEXW info{};
    info.lpAttributeList = attributes.list;
    // The null handles request console defaults even when the worker uses redirected streams.
    info.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
    auto product = launch({exe.native(), L"--ascii", L"--color", L"never", L"--no-history",
                           L"connect", L"postgres://someone@127.0.0.1:1/nothing?connect_timeout=2",
                           L"--file", (root / L"draft.sql").native()}, root, info, false);
    input.read.reset();
    output.write.reset();
    const HANDLE keys = GetStdHandle(STD_INPUT_HANDLE);
    bool sent_quit = false;
    for (;;) {
        const DWORD waited = WaitForSingleObject(product.get(), 10);
        if (waited == WAIT_OBJECT_0) break;
        check(waited != WAIT_FAILED, "wait on Ignatius");
        if (!remaining(deadline)) throw std::runtime_error("Ignatius input/exit deadline");
        if (sent_quit) continue;
        const DWORD drain_state = WaitForSingleObject(reader.get(), 0);
        check(drain_state != WAIT_FAILED, "poll output reader");
        if (drain_state == WAIT_OBJECT_0) throw std::runtime_error("ConPTY output ended before quit");
        DWORD available{};
        check(PeekNamedPipe(keys, nullptr, 0, nullptr, &available, nullptr), "driver input ended before quit");
        if (!available) continue;
        char bytes[1024];
        DWORD n{};
        const DWORD count = (std::min)(available, static_cast<DWORD>(sizeof(bytes)));
        check(ReadFile(keys, bytes, count, &n, nullptr), "read driver input");
        if (!n) throw std::runtime_error("driver input EOF before quit");
        write_bytes(input.write.get(), bytes, n);
        sent_quit = std::find(bytes, bytes + n, '\x11') != bytes + n;
    }
    if (!sent_quit) throw std::runtime_error("Ignatius exited before forwarded Ctrl+Q");
    expect_exit(product.get(), "Ignatius");
    // Neither EOF nor ClosePseudoConsole may be the reason Ignatius quit.
    input.write.reset();
    console.close();
    if (WaitForSingleObject(reader.get(), remaining(deadline)) != WAIT_OBJECT_0)
        throw std::runtime_error("ConPTY output drain deadline");
    DWORD reader_code{};
    check(GetExitCodeThread(reader.get(), &reader_code), "read ConPTY drain status");
    if (reader_code) throw std::runtime_error("ConPTY output drain failed");
}

Handle inherited_std_handle(DWORD kind) {
    HANDLE copy{};
    check(DuplicateHandle(GetCurrentProcess(), GetStdHandle(kind), GetCurrentProcess(), &copy,
                          0, TRUE, DUPLICATE_SAME_ACCESS), "duplicate driver stream");
    return Handle(copy);
}

bool job_empty(HANDLE job, ULONGLONG deadline) {
    for (;;) {
        JOBOBJECT_BASIC_ACCOUNTING_INFORMATION info{};
        if (!QueryInformationJobObject(job, JobObjectBasicAccountingInformation, &info, sizeof(info), nullptr))
            return false;
        if (!info.ActiveProcesses) return true;
        if (!remaining(deadline)) return false;
        Sleep(10);
    }
}

void supervise(const fs::path& exe, const fs::path& root) {
    const auto deadline = GetTickCount64() + 60000;
    std::wstring self(32768, L'\0');
    const DWORD count = GetModuleFileNameW(nullptr, self.data(), static_cast<DWORD>(self.size()));
    if (!count || count >= self.size()) throw std::runtime_error("resolve bridge executable");
    self.resize(count);

    Handle job(CreateJobObjectW(nullptr, nullptr));
    check(job != nullptr, "create private job");
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION limits{};
    limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    check(SetInformationJobObject(job.get(), JobObjectExtendedLimitInformation, &limits, sizeof(limits)),
          "configure kill-on-close job");

    auto in = inherited_std_handle(STD_INPUT_HANDLE);
    auto out = inherited_std_handle(STD_OUTPUT_HANDLE);
    auto err = inherited_std_handle(STD_ERROR_HANDLE);
    std::array<HANDLE, 3> streams{in.get(), out.get(), err.get()};
    HANDLE selected_job = job.get();
    // Assign atomically at creation. Even a supervisor cancellation during launch
    // cannot leave a live unassigned worker. Only its three streams are inherited.
    Attributes attributes(2);
    attributes.set(PROC_THREAD_ATTRIBUTE_JOB_LIST, &selected_job, sizeof(selected_job));
    attributes.set(PROC_THREAD_ATTRIBUTE_HANDLE_LIST, streams.data(), sizeof(streams));
    STARTUPINFOEXW info{};
    info.lpAttributeList = attributes.list;
    info.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
    info.StartupInfo.hStdInput = in.get();
    info.StartupInfo.hStdOutput = out.get();
    info.StartupInfo.hStdError = err.get();
    auto child = launch({self, L"--worker", exe.native(), root.native()}, root, info, true);
    try {
        BOOL member{};
        check(IsProcessInJob(child.get(), job.get(), &member), "check worker job membership");
        if (!member) throw std::runtime_error("worker outside private job");
        if (WaitForSingleObject(child.get(), remaining(deadline - 5000)) != WAIT_OBJECT_0)
            throw std::runtime_error("worker deadline or wait failure");
        expect_exit(child.get(), "ConPTY worker");
        if (!job_empty(job.get(), deadline - 2000)) throw std::runtime_error("job still contains processes");
    } catch (...) {
        const BOOL killed = TerminateJobObject(job.get(), failure_exit);
        const bool waited = WaitForSingleObject(child.get(), remaining(deadline)) == WAIT_OBJECT_0;
        const bool empty = job_empty(job.get(), deadline);
        if (!killed || !waited || !empty) std::fputs("ConPTY bridge: job cleanup unconfirmed\n", stderr);
        throw;
    }
    std::fputs("Ignatius exited with code 0 before ConPTY teardown. Private job is empty.\n", stderr);
}
} // namespace

int wmain(int argc, wchar_t** argv) {
    try {
        const bool inside = argc == 4 && std::wstring(argv[1]) == L"--worker";
        if (!inside && argc != 3) throw std::runtime_error("expected absolute executable and fixture directory");
        const fs::path exe(argv[inside ? 2 : 1]), root(argv[inside ? 3 : 2]);
        if (!exe.is_absolute() || !root.is_absolute()) throw std::runtime_error("expected absolute paths");
        if (inside) worker(exe, root);
        else supervise(exe, root);
        return 0;
    } catch (const std::exception& e) {
        std::fprintf(stderr, "ConPTY bridge: %s\n", e.what());
        return static_cast<int>(failure_exit);
    }
}
