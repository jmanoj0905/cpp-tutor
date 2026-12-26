#include <algorithm>
#include <iostream>
#include <string>
#include <unordered_map>
using namespace std;

// The length of the longest part of s in which no letter repeats.
int longestWithoutRepeats(const string& s) {
    unordered_map<char, int> lastSeen;
    int best = 0;
    int left = 0;
    for (int right = 0; right < (int)s.size(); right++) {
        char c = s[right];
        if (lastSeen.count(c) && lastSeen[c] >= left) {
            left = lastSeen[c] + 1;  // jump past the earlier c
        }
        lastSeen[c] = right;
        best = max(best, right - left + 1);
    }
    return best;
}

int main() {
    string s = "abcabdeb";
    cout << longestWithoutRepeats(s) << endl;
    return 0;
}
