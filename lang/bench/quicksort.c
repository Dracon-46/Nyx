#include <stdio.h>
#include <stdlib.h>
static void ordena(long long*a,long long lo,long long hi){ if(lo>=hi)return; long long p=a[(lo+hi)/2],i=lo,j=hi;
while(i<=j){ while(a[i]<p)i++; while(a[j]>p)j--; if(i<=j){long long t=a[i];a[i]=a[j];a[j]=t;i++;j--;} }
ordena(a,lo,j); ordena(a,i,hi); }
int main(void){ long long n=3000000,*a=malloc(n*8),x=42;
for(long long i=0;i<n;i++){ x=(x*1103515245+12345)%2147483648LL; a[i]=x; }
ordena(a,0,n-1); printf("%lld %lld %lld\n",a[0],a[n/2],a[n-1]); return 0;}
