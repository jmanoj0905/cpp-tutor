#include <string>
#include <utility>
#include <vector>
using namespace std;

struct Pair {
    int a, b;
    int more[8];
};

int twice(int n) {
    return n * 2;
}

vector<int> squares(int n) {
    vector<int> out;
    for (int i = 1; i <= n; i++) {
        out.push_back(twice(i));
    }
    return out;  // squares done
}

Pair make(int n) {
    Pair made{};
    made.a = n;
    made.b = (int)squares(n).size();  // calls while returned
    return made;                      // make done
}

vector<vector<int>> rows(int depth) {
    vector<vector<int>> all;
    if (depth > 0) {
        all = rows(depth - 1);
    }
    all.push_back({depth});
    return all;  // rows done
}

int main() {
    vector<int> result = squares(3);
    Pair p = make(2);                      // after result
    vector<vector<int>> nested = rows(2);  // after p
    int total = 0;                         // after nested
    for (int x : result) {
        int half = x / 2;
        total += half;  // in loop
    }
    string word = to_string(total) + "!" + to_string(p.b);  // before word
    vector<int> late{7, 8, 9};                              // before late
    return total + (int)word.size() + late[0];              // end
}
