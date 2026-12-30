import { useEffect, useState } from 'react';
import { useSearchParams } from 'react-router-dom';
import { Tabs, TabsContent, TabsList, TabsTrigger } from '@/components/ui/tabs';
import { FeatureHeader } from '@/components/layout/FeatureHeader';
import { PageActiveContext, useIsPageActive } from '@/components/layout/PageActiveContext';
import { TutorialLink } from '@/components/common/TutorialLink';
import { QueryTab } from './components/QueryTab';
import { BatchTab } from './components/BatchTab';
import { DataManageTab } from './components/DataManageTab';

const validTabs = ['query', 'batch', 'manage'];
export function AltaPage() {
  const [params, setParams] = useSearchParams();
  const isActive = useIsPageActive();
  const [tab, setTabState] = useState(() => {
    const requested = params.get('tab') || 'query';
    return validTabs.includes(requested) ? requested : 'query';
  });

  useEffect(() => {
    if (!isActive) return;
    const requested = params.get('tab');
    if (requested && validTabs.includes(requested)) {
      setTabState(requested);
    }
  }, [isActive, params]);

  const setTab = (value: string) => {
    setTabState(value);
    setParams(value === 'query' ? {} : { tab: value });
  };
  return (
    <div className="lt-feature space-y-6">
      <FeatureHeader eyebrow="COMPLIANCE / ALTA" title="Alta 禁运商品查询"
        description="按 HS Code 匹配禁运条目。请同时核对匹配位数、适用范围和例外条件；未命中不等于全面合规。"
        illustrationSrc="/illustrations/alta-inspection.svg"
        action={<TutorialLink featureId="alta" variant="outline" />}/>
      <Tabs value={tab} onValueChange={setTab} className="space-y-4">
        <TabsList>
          <TabsTrigger value="query">单码检查</TabsTrigger>
          <TabsTrigger value="batch">批量筛查</TabsTrigger>
          <TabsTrigger value="manage">禁运数据维护</TabsTrigger>
        </TabsList>
        <TabsContent value="query" forceMount className="space-y-4 data-[state=inactive]:hidden">
          <PageActiveContext.Provider value={isActive && tab === 'query'}>
            <QueryTab onSwitchToManage={() => setTab('manage')}/>
          </PageActiveContext.Provider>
        </TabsContent>
        <TabsContent value="batch" forceMount className="space-y-4 data-[state=inactive]:hidden">
          <PageActiveContext.Provider value={isActive && tab === 'batch'}>
            <BatchTab onSwitchToManage={() => setTab('manage')}/>
          </PageActiveContext.Provider>
        </TabsContent>
        <TabsContent value="manage" className="space-y-4"><DataManageTab/></TabsContent>
      </Tabs>
    </div>
  );
}
