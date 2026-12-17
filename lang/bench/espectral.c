#include <stdio.h>
#include <stdlib.h>
static double a(long long i,long long j){ return 1.0/(double)((i+j)*(i+j+1)/2+i+1); }
static void mav(double*v,double*av,long long n){ for(long long i=0;i<n;i++){ double s=0; for(long long j=0;j<n;j++) s+=a(i,j)*v[j]; av[i]=s; } }
static void matv(double*v,double*atv,long long n){ for(long long i=0;i<n;i++){ double s=0; for(long long j=0;j<n;j++) s+=a(j,i)*v[j]; atv[i]=s; } }
static void matav(double*v,double*o,double*t,long long n){ mav(v,t,n); matv(t,o,n); }
int main(void){ long long n=2000; double*u=malloc(n*8),*v=malloc(n*8),*t=malloc(n*8);
for(long long i=0;i<n;i++){u[i]=1;v[i]=0;t[i]=0;}
for(int k=0;k<10;k++){ matav(u,v,t,n); matav(v,u,t,n); }
double vbv=0,vv=0; for(long long i=0;i<n;i++){ vbv+=u[i]*v[i]; vv+=v[i]*v[i]; }
double r=vbv/vv,x=r; for(int k=0;k<60;k++) x=(x+r/x)/2.0;
printf("%lld\n",(long long)(x*1000000000.0)); return 0;}
