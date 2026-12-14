#include <list>
#include <forward_list>
int main() {
  std::list<int> l = {1, 2, 3};
  std::forward_list<int> f = {4, 5, 6};
  return l.size() + f.front();
}
