// Containers inside containers, as the memory view shows them. See nested.rs.
#include <bits/stdc++.h>
using namespace std;

template <class T> struct Box { T v; int n; };
struct Edge { int second; int first; };

int main() {
    pair<pair<int, int>, int> front = {{4, 5}, 6};
    pair<int, pair<int, int>> back = {7, {8, 9}};
    pair<Edge, int> edge = {{1, 2}, 3};
    map<pair<int, int>, int> memo;
    memo[{1, 2}] = 3;
    vector<set<int>> groups(2);
    groups[0].insert(5);
    vector<list<int>> chains(1);
    chains[0].push_back(1);
    vector<map<int, int>> tables(1);
    tables[0][1] = 2;
    pair<int, set<int>> tagged = {1, {2}};
    map<string, vector<string>> words;
    words["key"].push_back("one");
    words["key"].push_back("two");
    map<string, set<string>> tags;
    tags["a"].insert("z");
    map<int, map<int, int>> grid;
    grid[1][2] = 3;
    vector<vector<vector<int>>> cube(2, vector<vector<int>>(2, vector<int>(2, -1)));
    vector<vector<pair<int, int>>> adj = {{{1, 5}}, {}};
    vector<vector<string>> rows = {{"ab", "a string too long to be kept inside"}};
    unordered_map<string, vector<pair<int, string>>> times;
    times["alice"].push_back({1, "happy"});
    queue<pair<int, pair<int, int>>> states;
    states.push({1, {2, 3}});
    stack<int> c;
    c.push(8);
    Box<string> box = {"boxed", 4};
    unique_ptr<string> owned(new string("up"));
    optional<int> some = 4;
    optional<string> none;
    variant<int, string> either = string("text");
    string_view view = "view";
    function<int(int)> twice = [](int x) { return 2 * x; };
    vector<int> nums = {1, 2};
    vector<int>::iterator it = nums.begin();
    mutex lock;
    int base = 2;
    auto add = [&base, k = 3](int x) { return x + base + k; };
    shared_ptr<string> shared = make_shared<string>("together");
    puts("CHECK");
    return add(1) - 6;
}
