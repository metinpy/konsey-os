/* KonseyOS JavaScript motoru: ring 3'te, kendi adres uzayında çalışan tek atımlık program.
 * Girdiyi (dom.js, sayfa, adres, betikler) hazır eşlenmiş bellekten okur, sonucu çıktı alanına yazar ve çıkar.
 * Ağa, dosyaya, ekrana erişimi yoktur. İşletim sistemi kütüphanesi de yoktur: gereken her şey burada. */
#include <stdarg.h>
#include <stddef.h>
#include <stdint.h>
#include <string.h>
#include <stdlib.h>
#include <stdio.h>
#include <math.h>
#include <time.h>
#include <sys/time.h>
#include <pthread.h>
#include <errno.h>
#include "quickjs.h"

#define GIRDI ((const unsigned char *)0xFFFFFFFF90000000ull)
#define CIKTI ((unsigned char *)0xFFFFFFFF98000000ull)
#define CIKTI_BOYU (4u << 20)
#define YIGIT ((unsigned char *)0xFFFFFFFFA0000000ull)
#define YIGIT_BOYU (64u << 20)
/* betikler için yumuşak süre sınırı; çekirdeğin sert sınırı bundan uzundur */
#define SURE_MS 4000

/* ------------------------------------------------------------------ sistem çağrıları */
static long sistem(long no, long a1, long a2)
{
    long r;
    __asm__ volatile("syscall" : "=a"(r), "+D"(a1), "+S"(a2) : "a"(no) : "rcx", "r11", "rdx", "r8", "r9", "r10", "memory");
    return r;
}
static __attribute__((noreturn)) void cik(long kod)
{
    sistem(0, kod, 0);
    for (;;) {
    }
}
static void yaz(const char *s, size_t n)
{
    sistem(1, (long)s, n > 300 ? 300 : n);
}
static long simdi_ms(void)
{
    return sistem(3, 0, 0);
}

/* ------------------------------------------------------------------ bellek: boyut sınıflı serbest listeler */
#define SINIF_SAYISI 96
typedef struct Blok {
    size_t boyut; /* kullanıcıya ayrılan bayt */
    struct Blok *sonraki;
} Blok;
static Blok *serbest[SINIF_SAYISI];
static size_t tepe;

/* 16'dan başlayıp her ikiye katlamada dört ara adım */
static int sinif(size_t n, size_t *boy)
{
    size_t taban = 16, adim = 16;
    int i = 0;
    size_t s = 16;
    while (s < n) {
        s += adim;
        i++;
        if (s == taban * 2 || (taban == 16 && s == 64)) {
            taban = s;
            adim = s / 4;
        }
    }
    *boy = s;
    return i;
}

void *malloc(size_t n)
{
    size_t boy;
    Blok *b;
    int i;
    if (n > YIGIT_BOYU / 2)
        return NULL;
    i = sinif(n ? n : 1, &boy);
    if (i >= SINIF_SAYISI)
        return NULL;
    b = serbest[i];
    if (b) {
        serbest[i] = b->sonraki;
    } else {
        size_t gerek = (sizeof(Blok) + boy + 15) & ~(size_t)15;
        if (tepe + gerek > YIGIT_BOYU)
            return NULL;
        b = (Blok *)(YIGIT + tepe);
        tepe += gerek;
        b->boyut = boy;
    }
    return b + 1;
}
void free(void *p)
{
    Blok *b;
    size_t boy;
    int i;
    if (!p)
        return;
    b = (Blok *)p - 1;
    i = sinif(b->boyut, &boy);
    b->sonraki = serbest[i];
    serbest[i] = b;
}
size_t malloc_usable_size(void *p)
{
    return p ? ((Blok *)p - 1)->boyut : 0;
}
void *realloc(void *p, size_t n)
{
    void *y;
    size_t eski;
    if (!p)
        return malloc(n);
    if (!n) {
        free(p);
        return NULL;
    }
    eski = malloc_usable_size(p);
    if (n <= eski)
        return p;
    y = malloc(n);
    if (!y)
        return NULL;
    memcpy(y, p, eski);
    free(p);
    return y;
}

/* ------------------------------------------------------------------ dizi işlevleri */
void *memcpy(void *h, const void *k, size_t n)
{
    void *r = h;
    __asm__ volatile("rep movsb" : "+D"(h), "+S"(k), "+c"(n) : : "memory");
    return r;
}
void *memset(void *h, int c, size_t n)
{
    void *r = h;
    __asm__ volatile("rep stosb" : "+D"(h), "+c"(n) : "a"(c) : "memory");
    return r;
}
void *memmove(void *h, const void *k, size_t n)
{
    unsigned char *d = h;
    const unsigned char *s = k;
    if (d <= s || d >= s + n)
        return memcpy(h, k, n);
    while (n--)
        d[n] = s[n];
    return h;
}
int memcmp(const void *a, const void *b, size_t n)
{
    const unsigned char *x = a, *y = b;
    for (; n; n--, x++, y++)
        if (*x != *y)
            return *x - *y;
    return 0;
}
void *memchr(const void *a, int c, size_t n)
{
    const unsigned char *x = a;
    for (; n; n--, x++)
        if (*x == (unsigned char)c)
            return (void *)x;
    return NULL;
}
size_t strlen(const char *s)
{
    size_t n = 0;
    while (s[n])
        n++;
    return n;
}
int strcmp(const char *a, const char *b)
{
    while (*a && *a == *b)
        a++, b++;
    return (unsigned char)*a - (unsigned char)*b;
}
char *strchr(const char *s, int c)
{
    for (;; s++) {
        if (*s == (char)c)
            return (char *)s;
        if (!*s)
            return NULL;
    }
}
char *strrchr(const char *s, int c)
{
    const char *son = NULL;
    for (;; s++) {
        if (*s == (char)c)
            son = s;
        if (!*s)
            return (char *)son;
    }
}
int abs(int x)
{
    return x < 0 ? -x : x;
}

/* ------------------------------------------------------------------ biçimlendirme */
typedef struct {
    char *h;
    size_t boy, n;
} Tampon;
static void koy(Tampon *t, char c)
{
    if (t->n + 1 < t->boy)
        t->h[t->n] = c;
    t->n++;
}
int vsnprintf(char *h, size_t boy, const char *f, va_list ap)
{
    Tampon t = { h, boy, 0 };
    for (; *f; f++) {
        int sol = 0, sifir = 0, gen = 0, has = -1, uzun = 0;
        char sayi[48];
        const char *s = sayi;
        int n = 0;
        if (*f != '%') {
            koy(&t, *f);
            continue;
        }
        f++;
        for (;; f++) {
            if (*f == '-')
                sol = 1;
            else if (*f == '0')
                sifir = 1;
            else if (*f != '+' && *f != ' ' && *f != '#')
                break;
        }
        if (*f == '*') {
            gen = va_arg(ap, int);
            f++;
        }
        while (*f >= '0' && *f <= '9')
            gen = gen * 10 + *f++ - '0';
        if (*f == '.') {
            f++;
            has = 0;
            if (*f == '*') {
                has = va_arg(ap, int);
                f++;
            }
            while (*f >= '0' && *f <= '9')
                has = has * 10 + *f++ - '0';
        }
        while (*f == 'l' || *f == 'z' || *f == 'h' || *f == 't' || *f == 'j') {
            if (*f != 'h')
                uzun = 1;
            f++;
        }
        if (*f == 's') {
            s = va_arg(ap, const char *);
            if (!s)
                s = "(null)";
            while ((has < 0 || n < has) && s[n])
                n++;
        } else if (*f == 'c') {
            sayi[0] = (char)va_arg(ap, int);
            n = 1;
        } else if (*f == 'd' || *f == 'i' || *f == 'u' || *f == 'x' || *f == 'X' || *f == 'o' || *f == 'p') {
            unsigned long long v;
            int eksi = 0, taban = (*f == 'x' || *f == 'X' || *f == 'p') ? 16 : *f == 'o' ? 8 : 10;
            const char *rakam = *f == 'X' ? "0123456789ABCDEF" : "0123456789abcdef";
            int i = sizeof sayi;
            if (*f == 'd' || *f == 'i') {
                long long x = uzun ? va_arg(ap, long long) : va_arg(ap, int);
                eksi = x < 0;
                v = eksi ? -(unsigned long long)x : (unsigned long long)x;
            } else if (*f == 'p') {
                v = (uintptr_t)va_arg(ap, void *);
            } else {
                v = uzun ? va_arg(ap, unsigned long long) : va_arg(ap, unsigned);
            }
            do {
                sayi[--i] = rakam[v % taban];
                v /= taban;
            } while (v);
            if (eksi)
                sayi[--i] = '-';
            s = sayi + i;
            n = sizeof sayi - i;
        } else if (*f == 'f' || *f == 'g' || *f == 'e') {
            /* yalnızca hata iletilerinde geçer: tam sayı kısmı yeter */
            long long x = (long long)va_arg(ap, double);
            n = snprintf(sayi, sizeof sayi, "%lld", x);
        } else {
            sayi[0] = *f;
            n = 1;
        }
        if (!sol)
            for (; gen > n; gen--)
                koy(&t, sifir ? '0' : ' ');
        for (int i = 0; i < n; i++)
            koy(&t, s[i]);
        for (; gen > n; gen--)
            koy(&t, ' ');
    }
    if (boy)
        h[t.n < boy ? t.n : boy - 1] = 0;
    return (int)t.n;
}
int snprintf(char *h, size_t boy, const char *f, ...)
{
    va_list ap;
    va_start(ap, f);
    int n = vsnprintf(h, boy, f, ap);
    va_end(ap);
    return n;
}
int printf(const char *f, ...)
{
    (void)f;
    return 0;
}
int fprintf(FILE *d, const char *f, ...)
{
    (void)d;
    yaz(f, strlen(f));
    return 0;
}
int putchar(int c)
{
    return c;
}
int puts(const char *s)
{
    (void)s;
    return 0;
}
size_t fwrite(const void *p, size_t a, size_t b, FILE *f)
{
    (void)p;
    (void)a;
    (void)f;
    return b;
}
int fputc(int c, FILE *f)
{
    (void)f;
    return c;
}
FILE *stdout, *stderr;
void abort(void)
{
    yaz("[js] abort", 10);
    cik(0);
}
void __assert_fail(const char *a, const char *b, unsigned c, const char *d)
{
    (void)b;
    (void)c;
    (void)d;
    yaz(a, strlen(a));
    cik(0);
}

/* ------------------------------------------------------------------ zaman: UTC, kaba çözünürlük */
static uint64_t baslangic_unix_ms;
static long baslangic_ms;
static uint64_t unix_ms(void)
{
    return baslangic_unix_ms + (uint64_t)((simdi_ms() - baslangic_ms) / 100 * 100);
}
int gettimeofday(struct timeval *tv, void *tz)
{
    uint64_t m = unix_ms(), r = 0;
    (void)tz;
    /* Math.random tohumu buradan gelir: mikrosaniye kısmı rastgele */
    sistem(4, (long)&r, 3);
    tv->tv_sec = m / 1000;
    tv->tv_usec = (m % 1000) * 1000 + r % 1000;
    return 0;
}
int clock_gettime(clockid_t c, struct timespec *t)
{
    uint64_t m = unix_ms();
    (void)c;
    t->tv_sec = m / 1000;
    t->tv_nsec = (m % 1000) * 1000000;
    return 0;
}
struct tm *localtime_r(const time_t *z, struct tm *tm)
{
    (void)z;
    memset(tm, 0, sizeof *tm);
    return tm;
}

/* tek iş parçacığı: kilitler boş */
int pthread_mutex_lock(pthread_mutex_t *m) { (void)m; return 0; }
int pthread_mutex_unlock(pthread_mutex_t *m) { (void)m; return 0; }
int pthread_cond_init(pthread_cond_t *c, const pthread_condattr_t *a) { (void)c; (void)a; return 0; }
int pthread_cond_destroy(pthread_cond_t *c) { (void)c; return 0; }
int pthread_cond_signal(pthread_cond_t *c) { (void)c; return 0; }
int pthread_cond_wait(pthread_cond_t *c, pthread_mutex_t *m) { (void)c; (void)m; return 0; }
int pthread_cond_timedwait(pthread_cond_t *c, pthread_mutex_t *m, const struct timespec *t) { (void)c; (void)m; (void)t; return ETIMEDOUT; }
static int hata_no;
int *__errno_location(void) { return &hata_no; }

/* ------------------------------------------------------------------ matematik (x87) */
typedef long double ld;
static ld x_log2(ld x, ld carpan) /* carpan * log2(x) */
{
    ld r;
    __asm__("fyl2x" : "=t"(r) : "0"(x), "u"(carpan) : "st(1)");
    return r;
}
static ld x_us2(ld x) /* 2^x */
{
    ld t, k, r;
    if (x > 20000)
        return __builtin_infl();
    if (x < -20000)
        return 0;
    __asm__("frndint" : "=t"(t) : "0"(x));
    k = x - t;
    __asm__("f2xm1" : "=t"(r) : "0"(k));
    r += 1;
    __asm__("fscale" : "=t"(r) : "0"(r), "u"(t));
    return r;
}
static ld ln_(ld x) { return x_log2(x, 0.693147180559945309417232121458176568L); }
static ld us_(ld x) { return x_us2(x * 1.442695040888963407359924681001892137L); }
double fabs(double x) { return __builtin_fabs(x); }
double sqrt(double x)
{
    double r;
    __asm__("sqrtsd %1, %0" : "=x"(r) : "x"(x));
    return r;
}
double trunc(double x)
{
    if (!(fabs(x) < 4503599627370496.0))
        return x;
    double r = (double)(long long)x;
    return __builtin_copysign(r, x);
}
double floor(double x)
{
    double r = trunc(x);
    return r > x ? r - 1 : r;
}
double ceil(double x)
{
    double r = trunc(x);
    return r < x ? __builtin_copysign(r + 1, x) : r;
}
double round(double x)
{
    double r = trunc(x);
    return fabs(x - r) >= 0.5 ? r + __builtin_copysign(1.0, x) : r;
}
long lrint(double x)
{
    long r;
    __asm__("cvtsd2si %1, %0" : "=r"(r) : "x"(x));
    return r;
}
double fmin(double a, double b) { return a != a ? b : b != b ? a : a < b ? a : b; }
double fmax(double a, double b) { return a != a ? b : b != b ? a : a > b ? a : b; }
double fmod(double x, double y)
{
    ld r = x;
    unsigned short sw;
    if (__builtin_isinf(x) || y == 0 || x != x || y != y)
        return __builtin_nan("");
    if (__builtin_isinf(y))
        return x;
    do {
        __asm__("fprem; fnstsw %1" : "+t"(r), "=a"(sw) : "u"((ld)y));
    } while (sw & 0x400);
    return (double)r;
}
double modf(double x, double *i)
{
    *i = trunc(x);
    return __builtin_isinf(x) ? __builtin_copysign(0.0, x) : __builtin_copysign(x - *i, x);
}
double exp(double x) { return x != x ? x : (double)us_(x); }
double log(double x) { return x < 0 ? __builtin_nan("") : x == 0 ? -__builtin_inf() : __builtin_isinf(x) || x != x ? x : (double)ln_(x); }
double log2(double x) { return x < 0 ? __builtin_nan("") : x == 0 ? -__builtin_inf() : __builtin_isinf(x) || x != x ? x : (double)x_log2(x, 1); }
double log10(double x) { return x < 0 ? __builtin_nan("") : x == 0 ? -__builtin_inf() : __builtin_isinf(x) || x != x ? x : (double)x_log2(x, 0.301029995663981195213738894724493027L); }
double log1p(double x) { return fabs(x) < 1e-5 ? x - x * x / 2 : log(1 + x); }
double expm1(double x) { return fabs(x) < 1e-5 ? x + x * x / 2 : exp(x) - 1; }
double pow(double x, double y)
{
    int tam, tek;
    if (y == 0 || x == 1)
        return 1;
    if (x != x || y != y)
        return __builtin_nan("");
    tam = trunc(y) == y;
    tek = tam && fabs(y) < 9007199254740992.0 && fmod(y, 2) != 0;
    if (__builtin_isinf(y)) {
        double a = fabs(x);
        return a == 1 ? 1 : (a > 1) == (y > 0) ? __builtin_inf() : 0;
    }
    if (x == 0)
        return y > 0 ? (tek ? x : 0) : (tek ? __builtin_copysign(__builtin_inf(), x) : __builtin_inf());
    if (__builtin_isinf(x)) {
        double r = y > 0 ? __builtin_inf() : 0;
        return x < 0 && tek ? -r : r;
    }
    if (tam && fabs(y) <= 64) {
        ld r = 1, b = x;
        for (int n = (int)fabs(y); n; n >>= 1, b *= b)
            if (n & 1)
                r *= b;
        return (double)(y < 0 ? 1 / r : r);
    }
    if (x < 0 && !tam)
        return __builtin_nan("");
    double r = (double)x_us2(x_log2(fabs(x), y));
    return x < 0 && tek ? -r : r;
}
double cbrt(double x) { return x == 0 || x != x || __builtin_isinf(x) ? x : __builtin_copysign((double)x_us2(x_log2(fabs(x), 1) / 3), x); }
double sin(double x)
{
    ld r;
    if (__builtin_isinf(x))
        return __builtin_nan("");
    __asm__("fsin" : "=t"(r) : "0"((ld)fmod(x, 6.283185307179586476925286766559)));
    return x == 0 ? x : (double)r;
}
double cos(double x)
{
    ld r;
    if (__builtin_isinf(x))
        return __builtin_nan("");
    __asm__("fcos" : "=t"(r) : "0"((ld)fmod(x, 6.283185307179586476925286766559)));
    return (double)r;
}
double tan(double x) { return x == 0 ? x : sin(x) / cos(x); }
double atan2(double y, double x)
{
    ld r;
    __asm__("fpatan" : "=t"(r) : "0"((ld)x), "u"((ld)y) : "st(1)");
    return (double)r;
}
double atan(double x) { return atan2(x, 1); }
double asin(double x) { return fabs(x) > 1 ? __builtin_nan("") : atan2(x, sqrt((1 - x) * (1 + x))); }
double acos(double x) { return fabs(x) > 1 ? __builtin_nan("") : atan2(sqrt((1 - x) * (1 + x)), x); }
double sinh(double x) { return x == 0 ? x : (exp(x) - exp(-x)) / 2; }
double cosh(double x) { return (exp(x) + exp(-x)) / 2; }
double tanh(double x) { return x == 0 ? x : fabs(x) > 30 ? __builtin_copysign(1.0, x) : (exp(x) - exp(-x)) / (exp(x) + exp(-x)); }
double asinh(double x) { return x == 0 || __builtin_isinf(x) ? x : __builtin_copysign(log(fabs(x) + sqrt(x * x + 1)), x); }
double acosh(double x) { return x < 1 ? __builtin_nan("") : log(x + sqrt(x * x - 1)); }
double atanh(double x) { return x == 0 ? x : 0.5 * log((1 + x) / (1 - x)); }
double hypot(double x, double y)
{
    if (__builtin_isinf(x) || __builtin_isinf(y))
        return __builtin_inf();
    ld a = x, b = y;
    double r;
    __asm__("fsqrt" : "=t"(a) : "0"(a * a + b * b));
    r = (double)a;
    return r;
}

/* ------------------------------------------------------------------ motor */
static const char *parca_al(const unsigned char **p, size_t *boy)
{
    uint32_t n;
    const char *s;
    memcpy(&n, *p, 4);
    s = (const char *)(*p + 4);
    *p += 4 + n + 1;
    *boy = n;
    return s;
}

static int kes(JSRuntime *rt, void *o)
{
    (void)rt;
    (void)o;
    return simdi_ms() - baslangic_ms > SURE_MS;
}

static void hata_yaz(JSContext *c)
{
    JSValue e = JS_GetException(c);
    const char *s = JS_ToCString(c, e);
    if (s) {
        char b[260];
        int n = snprintf(b, sizeof b, "[js] hata: %s\n", s);
        yaz(b, n < (int)sizeof b ? n : (int)sizeof b - 1);
        JS_FreeCString(c, s);
    }
    JS_FreeValue(c, e);
}

static void isler(JSRuntime *rt)
{
    JSContext *c;
    for (int i = 0; i < 20000 && !kes(rt, NULL); i++) {
        int r = JS_ExecutePendingJob(rt, &c);
        if (r == 0)
            break;
        if (r < 0)
            hata_yaz(c);
    }
}

static void calistir(JSContext *c, const char *kod, size_t n, const char *ad)
{
    JSValue v = JS_Eval(c, kod, n, ad, JS_EVAL_TYPE_GLOBAL);
    if (JS_IsException(v))
        hata_yaz(c);
    JS_FreeValue(c, v);
}

static void zamanlayicilar(JSRuntime *rt, JSContext *c)
{
    for (int tur = 0; tur < 2000 && !kes(rt, NULL); tur++) {
        JSValue v = JS_Eval(c, "__zamanlayici()", 15, "zaman", JS_EVAL_TYPE_GLOBAL);
        int devam = !JS_IsException(v) && JS_ToBool(c, v) > 0;
        if (JS_IsException(v))
            hata_yaz(c);
        JS_FreeValue(c, v);
        isler(rt);
        if (!devam)
            break;
    }
}

__attribute__((noreturn, force_align_arg_pointer)) void _start(uint64_t unix_baslangic)
{
    const unsigned char *p = GIRDI;
    size_t dom_n, html_n, url_n, n;
    const char *dom, *html, *url, *kod;
    uint32_t betik_sayisi;
    __asm__ volatile("fninit");
    baslangic_unix_ms = unix_baslangic;
    baslangic_ms = simdi_ms();
    dom = parca_al(&p, &dom_n);
    html = parca_al(&p, &html_n);
    url = parca_al(&p, &url_n);
    memcpy(&betik_sayisi, p, 4);
    p += 4;
    const unsigned char *ek = p;
    for (uint32_t i = 0; i < betik_sayisi; i++)
        parca_al(&ek, &n);

    JSRuntime *rt = JS_NewRuntime();
    if (!rt)
        cik(0);
    JS_SetMemoryLimit(rt, 40u << 20);
    JS_SetMaxStackSize(rt, 1u << 20);
    JSContext *c = JS_NewContext(rt);
    if (!c)
        cik(0);
    calistir(c, dom, dom_n, "dom.js");
    JSValue g = JS_GetGlobalObject(c);
    JS_SetPropertyStr(c, g, "__html", JS_NewStringLen(c, html, html_n));
    JS_SetPropertyStr(c, g, "__adres", JS_NewStringLen(c, url, url_n));
    calistir(c, "__kur()", 7, "kur");
    uint32_t adet;
    memcpy(&adet, ek, 4);
    ek += 4;
    for (uint32_t i = 0; i < adet; i++) {
        size_t un, yn;
        const char *u = parca_al(&ek, &un);
        const char *y = parca_al(&ek, &yn);
        JS_SetPropertyStr(c, g, "__u", JS_NewStringLen(c, u, un));
        JS_SetPropertyStr(c, g, "__y", JS_NewStringLen(c, y, yn));
        calistir(c, "__yanit(__u,__y)", 16, "yanit");
    }
    /* süre sınırı yalnızca sayfa betiklerine uygulanır */
    JS_SetInterruptHandler(rt, kes, NULL);
    for (uint32_t i = 0; i < betik_sayisi; i++) {
        kod = parca_al(&p, &n);
        if (kes(rt, NULL))
            break;
        JS_SetPropertyStr(c, g, "__sira", JS_NewInt32(c, (int)i));
        calistir(c, "__betik_basla(__sira)", 21, "sira");
        calistir(c, kod, n, "betik");
        isler(rt);
    }
    calistir(c, "__olaylar()", 11, "olay");
    isler(rt);
    zamanlayicilar(rt, c);
    memcpy(&adet, ek, 4);
    ek += 4;
    for (uint32_t i = 0; i < adet && !kes(rt, NULL); i++) {
        const char *t = parca_al(&ek, &n);
        JS_SetPropertyStr(c, g, "__t", JS_NewStringLen(c, t, n));
        calistir(c, "__tikla(__t)", 12, "tik");
        isler(rt);
        zamanlayicilar(rt, c);
    }
    /* serileştirme süre sınırına takılmasın */
    JS_SetInterruptHandler(rt, NULL, NULL);
    JSValue s = JS_Eval(c, "__yaz()", 7, "yaz", JS_EVAL_TYPE_GLOBAL);
    if (JS_IsException(s)) {
        hata_yaz(c);
        cik(0);
    }
    size_t cn = 0;
    const char *cikan = JS_ToCStringLen(c, &cn, s);
    if (!cikan)
        cik(0);
    if (cn > CIKTI_BOYU)
        cn = CIKTI_BOYU;
    memcpy(CIKTI, cikan, cn);
    cik((long)cn);
}
