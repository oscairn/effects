// SPDX-License-Identifier: AGPL-3.0-or-later
// Dumps the C++ rate matcher's fits (sst-effects' src/oscairn-clap/effects/RateMatch.h, header-only) for a fixed list
// of 44.1 kHz designs, so dsp/tests/ratematch.rs can check the Rust port against them.
//
//   clang++ -O2 -std=c++20 -I <sst-effects>/src/oscairn-clap/effects ratematch_dump.cpp -o ratematch_dump
//   ./ratematch_dump > ratematch_expected.txt
//
// Lines: "M" a new matcher; "I rate n slots... (b0 b1 b2 a1 a2)xn" a match; "O count counts... (b0 b1 b2 a1 a2)xcount"
// its result; "N (b0 b1 b2 a1 a2)x3 w0 w1 w2 r0 r1 r2" a network; "P count (b0 b1 b2 a1 a2)xcount" its sections.
#include "RateMatch.h"

#include <cstdio>
#include <memory>
#include <vector>

using namespace oscairn_fx::eq::rate;
constexpr double R44 = 44100;

// The design functions of FiveBandEq.h at 44.1 kHz (copied: that header needs sst).
Section peaking(double hz, double gainDb, double q)
{
    const double A = std::pow(10.0, gainDb / 40);
    const double r = std::clamp(1.25517 - 4.8172e-5 * hz - 0.1 * std::log10(q), 0.05, 1.0);
    const double qe = q * std::pow(10.0, -std::abs(gainDb) / 40) * r;
    const double w0 = 2 * M_PI * hz / R44, al = std::sin(w0) / (2 * qe), c = std::cos(w0);
    const double d0 = 1 + al / A;
    return {{(1 + al * A) / d0, -2 * c / d0, (1 - al * A) / d0}, {1, -2 * c / d0, (1 - al / A) / d0}};
}
Section shelf(double hz, double gainDb, bool high)
{
    const double A = std::pow(10.0, std::abs(gainDb) / 40), G = std::pow(10.0, gainDb / 40);
    const double W = std::tan(M_PI * std::min(hz, 0.49 * R44) / R44) * (high ? 1 / A : A);
    const double w0 = 2 * M_PI * std::atan(W) / M_PI;
    const double q = 1 / std::sqrt((G + 1 / G) * (1 / 0.5 - 1) + 2);
    const double c = std::cos(w0), s2 = 2 * std::sqrt(G) * std::sin(w0) / (2 * q);
    double b[3], a[3];
    if (high)
    {
        b[0] = G * ((G + 1) + (G - 1) * c + s2), b[1] = -2 * G * ((G - 1) + (G + 1) * c), b[2] = G * ((G + 1) + (G - 1) * c - s2);
        a[0] = (G + 1) - (G - 1) * c + s2, a[1] = 2 * ((G - 1) - (G + 1) * c), a[2] = (G + 1) - (G - 1) * c - s2;
    }
    else
    {
        b[0] = G * ((G + 1) - (G - 1) * c + s2), b[1] = 2 * G * ((G - 1) - (G + 1) * c), b[2] = G * ((G + 1) - (G - 1) * c - s2);
        a[0] = (G + 1) + (G - 1) * c + s2, a[1] = -2 * ((G - 1) + (G + 1) * c), a[2] = (G + 1) + (G - 1) * c - s2;
    }
    return {{b[0] / a[0], b[1] / a[0], b[2] / a[0]}, {1, a[1] / a[0], a[2] / a[0]}};
}
Section firstOrderShelf(double hz, double db, bool high)
{
    const double K = std::tan(M_PI * std::min(hz, 0.49 * R44) / R44), A = std::pow(10.0, std::abs(db) / 20);
    double c1 = 1, c0 = K, d1 = 1, d0 = K;
    if (!high)
        (db >= 0 ? c0 : d0) = K * A;
    else
        (db >= 0 ? c1 : d1) = A;
    const double D = d1 + d0;
    return {{(c1 + c0) / D, (c0 - c1) / D, 0}, {1, (d0 - d1) / D, 0}};
}
Section bandPass(double hz, double q)
{
    const double w0 = 2 * M_PI * hz / R44, al = std::sin(w0) / (2 * q), c = std::cos(w0), d0 = 1 + al;
    return {{al / d0, 0, -al / d0}, {1, -2 * c / d0, (1 - al) / d0}};
}

void put(const Section &s) { std::printf(" %.17g %.17g %.17g %.17g %.17g", s.b[0], s.b[1], s.b[2], s.a[1], s.a[2]); }

void match(Matcher &m, double rate, const std::vector<Section> &in, const std::vector<int> &slots)
{
    std::printf("I %.17g %zu", rate, in.size());
    for (int s : slots)
        std::printf(" %d", s);
    for (auto &s : in)
        put(s);
    std::printf("\n");
    Section out[15];
    int counts[5]{};
    const int n = m.match(in.data(), (int)in.size(), rate, out, slots.data(), counts);
    std::printf("O %d", n);
    for (size_t i = 0; i < in.size(); ++i)
        std::printf(" %d", counts[i]);
    for (int i = 0; i < n; ++i)
        put(out[i]);
    std::printf("\n");
}

int main()
{
    const double rates[] = {22050, 48000, 88200, 96000, 192000};
    for (double rate : rates)
    {
        std::vector<Section> single;
        for (double hz : {100.0, 250.0, 1000.0})
            for (double db : {-12.0, 6.0, 12.0})
                single.push_back(firstOrderShelf(hz, db, false));
        for (double hz : {2000.0, 8000.0, 16000.0})
            for (double db : {-12.0, 6.0})
                single.push_back(firstOrderShelf(hz, db, true));
        for (double hz : {80.0, 1000.0, 10000.0})
            for (double g : {-12.0, 9.0})
                for (double q : {0.7, 4.0})
                    single.push_back(peaking(hz, g, q));
        single.push_back(shelf(200, 6, false));
        single.push_back(shelf(6000, -9, true));
        for (auto &s : single)
        {
            auto m = std::make_unique<Matcher>();
            std::printf("M\n");
            match(*m, rate, {s}, {0});
        }
        // a whole five-band EQ, its slots
        {
            auto m = std::make_unique<Matcher>();
            std::printf("M\n");
            match(*m, rate, {shelf(120, 4, false), peaking(400, -6, 1.2), peaking(1800, 3, 0.8), peaking(5000, -2, 2), shelf(9000, 5, true)},
                  {0, 1, 2, 3, 4});
            // one band moved a little: the previous fits as starts
            match(*m, rate, {shelf(120, 4, false), peaking(420, -6.5, 1.2), peaking(1800, 3, 0.8), peaking(5000, -2, 2), shelf(9000, 5, true)},
                  {0, 1, 2, 3, 4});
            // a band left out
            match(*m, rate, {shelf(120, 4, false), peaking(1800, 3, 0.8), shelf(9000, 5, true)}, {0, 2, 4});
        }
        // a gain sweep on one matcher
        {
            auto m = std::make_unique<Matcher>();
            std::printf("M\n");
            for (double g = 0.5; g <= 3.01; g += 0.5)
                match(*m, rate, {peaking(1000, g, 1.0)}, {0});
        }
        // the delays' output EQ: two first-order shelves in their slots
        {
            auto m = std::make_unique<Matcher>();
            std::printf("M\n");
            match(*m, rate, {firstOrderShelf(250, 3, false), firstOrderShelf(4000, -4, true)}, {0, 1});
        }
    }
    // networks (rate independent)
    const Section bp[3] = {bandPass(300, 1.1), bandPass(1500, 0.9), bandPass(6000, 1.6)};
    const double weights[][3] = {{1, 0.5, -0.4}, {-0.6, 0.8, 0.3}, {2, -0.5, 1}};
    const int roles[][3] = {{1, 1, -1}, {-1, 1, 1}, {1, -1, 0}, {1, 1, 1}, {-1, -1, -1}};
    for (auto &w : weights)
        for (auto &r : roles)
        {
            double wt[3];
            for (int i = 0; i < 3; ++i)
                wt[i] = r[i] < 0 ? -std::abs(w[i]) / (1 + std::abs(w[i])) : std::abs(w[i]); // a cut's 1/G - 1
            std::printf("N");
            for (auto &s : bp)
                put(s);
            std::printf(" %.17g %.17g %.17g %d %d %d\n", wt[0], wt[1], wt[2], r[0], r[1], r[2]);
            Section out[3];
            const int n = networkSections(bp, wt, r, out);
            std::printf("P %d", n);
            for (int i = 0; i < n; ++i)
                put(out[i]);
            std::printf("\n");
        }
}
